//! Loaded-latency measurements with observed transfer overlap.
//!
//! A running HTTP task alone is not load evidence. Each graded sample must
//! overlap successful download body progress, or upload body progress from a
//! request the server subsequently accepted. Missing directions stay ungraded.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::task::JoinSet;

use super::ping::{self, PingEvidence, PingStats};
use crate::config::Config;

const TARGET: &str = "1.1.1.1";
const IDLE_PROBES: u32 = 5;
const DOWNLOAD_PROBES: u32 = 12;
const UPLOAD_PROBES: u32 = 8;
const DOWNLOAD_STREAMS: usize = 4;
const UPLOAD_STREAMS: usize = 2;
const DOWNLOAD_URL: &str = "https://speed.cloudflare.com/__down?bytes=100000000";
const UPLOAD_URL: &str = "https://speed.cloudflare.com/__up";
const UPLOAD_BYTES: usize = 10_000_000;
const UPLOAD_CHUNK_BYTES: usize = 64 * 1024;
const MODULE_BUDGET: Duration = Duration::from_secs(35);
const RETRY_DELAY: Duration = Duration::from_millis(500);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(750);
const MIN_LOADED_SAMPLES: usize = 3;
const MIN_OVERLAP_BYTES: u64 = 16 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum BufferbloatEvidence {
    Complete,
    Partial,
    Unavailable,
    IdleOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LoadEvidence {
    Measured,
    SkippedFast,
    ByteBudget,
    BaselineUnavailable,
    NoVerifiedTransfer,
    InsufficientSamples,
    TimedOut,
}

impl LoadEvidence {
    pub fn description(self) -> &'static str {
        match self {
            Self::Measured => "Measured with transfer overlap",
            Self::SkippedFast => "Not measured (--fast)",
            Self::ByteBudget => "Not measured (speed byte limit)",
            Self::BaselineUnavailable => "Not measured (idle baseline unavailable)",
            Self::NoVerifiedTransfer => "No successful transfer overlap observed",
            Self::InsufficientSamples => "Too few samples with transfer overlap",
            Self::TimedOut => "Phase timed out before enough loaded samples",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct BufferbloatResult {
    pub unloaded_latency_ms: Option<f64>,
    pub loaded_latency_ms: Option<f64>,
    /// Overall grade exists only when both directions were measured.
    pub grade: Option<String>,
    pub bloat_ms: Option<f64>,
    pub description: String,
    pub measurement: BufferbloatEvidence,
    pub idle_evidence: PingEvidence,
    pub download_evidence: LoadEvidence,
    pub upload_evidence: LoadEvidence,
    pub download_bloat_ms: Option<f64>,
    pub upload_loaded_latency_ms: Option<f64>,
    pub upload_bloat_ms: Option<f64>,
    pub download_grade: Option<String>,
    pub upload_grade: Option<String>,
    pub samples_idle: u32,
    /// Samples qualified by observed transfer overlap, used in the median.
    pub samples_download: u32,
    pub samples_upload: u32,
    pub samples_download_observed: u32,
    pub samples_upload_observed: u32,
    pub download_overlap_bytes: u64,
    pub upload_overlap_bytes: u64,
}

pub async fn collect(config: &Config) -> Option<BufferbloatResult> {
    let deadline = tokio::time::Instant::now() + MODULE_BUDGET;
    let idle = tokio::time::timeout_at(deadline, ping::run_ping(TARGET, IDLE_PROBES))
        .await
        .unwrap_or_else(|_| PingStats::unavailable(IDLE_PROBES, PingEvidence::TimedOut));

    let skip = if config.skip_speed {
        Some(LoadEvidence::SkippedFast)
    } else if config.speed_max_bytes.is_some() {
        // The speed engine owns the caller's byte allowance. Do not silently
        // add a separate, unlimited saturation test after that allowance.
        Some(LoadEvidence::ByteBudget)
    } else if idle.evidence != PingEvidence::Complete || idle.received() < 3 {
        Some(LoadEvidence::BaselineUnavailable)
    } else {
        None
    };
    let (download, upload) = if let Some(reason) = skip {
        (
            LoadedPhase::unavailable(reason),
            LoadedPhase::unavailable(reason),
        )
    } else {
        let download = loaded_phase(Load::Download, DOWNLOAD_PROBES, deadline).await;
        let upload = loaded_phase(Load::Upload, UPLOAD_PROBES, deadline).await;
        (download, upload)
    };
    Some(build_result(&idle, download, upload))
}

fn build_result(idle: &PingStats, download: LoadedPhase, upload: LoadedPhase) -> BufferbloatResult {
    let baseline = median(&idle.times_ms);
    let dl_median = download.median();
    let ul_median = upload.median();
    let dl_bloat = baseline.zip(dl_median).map(|(idle, loaded)| loaded - idle);
    let ul_bloat = baseline.zip(ul_median).map(|(idle, loaded)| loaded - idle);
    let dl_grade = dl_bloat.map(grade_delta);
    let ul_grade = ul_bloat.map(grade_delta);
    let overall = dl_grade.zip(ul_grade).map(|(a, b)| worse_grade(a, b));
    let measurement = match (dl_grade, ul_grade) {
        (Some(_), Some(_)) => BufferbloatEvidence::Complete,
        (Some(_), None) | (None, Some(_)) => BufferbloatEvidence::Partial,
        _ if matches!(
            download.evidence,
            LoadEvidence::SkippedFast | LoadEvidence::ByteBudget
        ) =>
        {
            BufferbloatEvidence::IdleOnly
        }
        _ => BufferbloatEvidence::Unavailable,
    };
    let description = match overall {
        Some(grade) => describe(grade).to_string(),
        None if measurement == BufferbloatEvidence::Partial => {
            "One direction measured; overall grade unavailable".to_string()
        }
        None => "Loaded latency not measured; no bufferbloat grade".to_string(),
    };
    BufferbloatResult {
        unloaded_latency_ms: baseline,
        loaded_latency_ms: dl_median,
        grade: overall.map(str::to_string),
        bloat_ms: dl_bloat,
        description,
        measurement,
        idle_evidence: idle.evidence,
        download_evidence: download.evidence,
        upload_evidence: upload.evidence,
        download_bloat_ms: dl_bloat,
        upload_loaded_latency_ms: ul_median,
        upload_bloat_ms: ul_bloat,
        download_grade: dl_grade.map(str::to_string),
        upload_grade: ul_grade.map(str::to_string),
        samples_idle: idle.received(),
        samples_download: download.times_ms.len() as u32,
        samples_upload: upload.times_ms.len() as u32,
        samples_download_observed: download.observed,
        samples_upload_observed: upload.observed,
        download_overlap_bytes: download.overlap_bytes,
        upload_overlap_bytes: upload.overlap_bytes,
    }
}

#[derive(Clone, Copy)]
enum Load {
    Download,
    Upload,
}

struct LoadedPhase {
    evidence: LoadEvidence,
    times_ms: Vec<f64>,
    observed: u32,
    overlap_bytes: u64,
}

impl LoadedPhase {
    fn unavailable(evidence: LoadEvidence) -> Self {
        Self {
            evidence,
            times_ms: Vec::new(),
            observed: 0,
            overlap_bytes: 0,
        }
    }

    fn median(&self) -> Option<f64> {
        (self.evidence == LoadEvidence::Measured)
            .then(|| median(&self.times_ms))
            .flatten()
    }
}

#[derive(Default)]
struct Sample {
    latency_ms: Option<f64>,
    // Zero identifies downloaded bytes from a successful response. Uploads
    // are qualified by their own HTTP acknowledgement after the sample.
    transfers: HashMap<u64, u64>,
}

#[derive(Default)]
struct TransferTrace {
    samples: Vec<Sample>,
    active: Option<usize>,
    accepted_uploads: HashSet<u64>,
    completed_upload_bodies: HashSet<u64>,
    next_request: u64,
}

impl TransferTrace {
    fn start_sample(&mut self) {
        self.active = Some(self.samples.len());
        self.samples.push(Sample::default());
    }

    fn end_sample(&mut self, latency: Option<f64>) {
        if let Some(index) = self.active.take() {
            self.samples[index].latency_ms = latency;
        }
    }

    fn record(&mut self, bytes: usize, request: u64) {
        if let Some(index) = self.active {
            *self.samples[index].transfers.entry(request).or_default() += bytes as u64;
        }
    }

    fn overlap_bytes(&self, sample: &Sample) -> u64 {
        sample
            .transfers
            .iter()
            .filter(|(request, _)| **request == 0 || self.accepted_uploads.contains(request))
            .map(|(_, bytes)| *bytes)
            .sum()
    }
}

type SharedTrace = Arc<Mutex<TransferTrace>>;

fn with_trace<T>(trace: &SharedTrace, op: impl FnOnce(&mut TransferTrace) -> T) -> T {
    op(&mut trace
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()))
}

/// JoinSet aborts all owned HTTP tasks when this future is dropped, including
/// cancellation during ramp-up, ping, or the module deadline. Normal completion
/// also awaits their cancellation before returning any measurements.
async fn loaded_phase(
    load: Load,
    probes: u32,
    module_deadline: tokio::time::Instant,
) -> LoadedPhase {
    let deadline = module_deadline
        .min(tokio::time::Instant::now() + Duration::from_secs(u64::from(probes) + 2));
    if deadline <= tokio::time::Instant::now() {
        return LoadedPhase::unavailable(LoadEvidence::TimedOut);
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return LoadedPhase::unavailable(LoadEvidence::NoVerifiedTransfer);
    };
    let trace = SharedTrace::default();
    let mut tasks = JoinSet::new();
    let streams = match load {
        Load::Download => DOWNLOAD_STREAMS,
        Load::Upload => UPLOAD_STREAMS,
    };
    for _ in 0..streams {
        tasks.spawn(generate_load(
            client.clone(),
            load,
            trace.clone(),
            DOWNLOAD_URL.to_string(),
            UPLOAD_URL.to_string(),
        ));
    }

    let mut timed_out = false;
    for _ in 0..probes {
        with_trace(&trace, TransferTrace::start_sample);
        let measurement = tokio::time::timeout_at(deadline, ping::run_ping(TARGET, 1)).await;
        let latency = measurement
            .as_ref()
            .ok()
            .filter(|stats| stats.evidence == PingEvidence::Complete)
            .and_then(|stats| stats.avg_ms());
        with_trace(&trace, |trace| trace.end_sample(latency));
        if measurement.is_err() {
            timed_out = true;
            break;
        }
        if tokio::time::timeout_at(deadline, tokio::time::sleep(SAMPLE_INTERVAL))
            .await
            .is_err()
        {
            timed_out = true;
            break;
        }
    }

    tasks.abort_all();
    while tasks.join_next().await.is_some() {}
    let trace_guard = trace.lock().unwrap_or_else(|p| p.into_inner());
    finish_phase(&trace_guard, timed_out)
}

fn finish_phase(trace: &TransferTrace, timed_out: bool) -> LoadedPhase {
    let mut times_ms = Vec::new();
    let mut overlap_bytes = 0;
    let mut observed = 0;
    for sample in &trace.samples {
        let Some(latency) = sample.latency_ms else {
            continue;
        };
        observed += 1;
        let bytes = trace.overlap_bytes(sample);
        if bytes >= MIN_OVERLAP_BYTES {
            times_ms.push(latency);
            overlap_bytes += bytes;
        }
    }
    let evidence = if times_ms.len() >= MIN_LOADED_SAMPLES {
        LoadEvidence::Measured
    } else if timed_out {
        LoadEvidence::TimedOut
    } else if times_ms.is_empty() {
        LoadEvidence::NoVerifiedTransfer
    } else {
        LoadEvidence::InsufficientSamples
    };
    LoadedPhase {
        evidence,
        times_ms,
        observed,
        overlap_bytes,
    }
}

async fn generate_load(
    client: reqwest::Client,
    load: Load,
    trace: SharedTrace,
    download_url: String,
    upload_url: String,
) {
    loop {
        let succeeded = match load {
            Load::Download => download_once(&client, &trace, &download_url).await,
            Load::Upload => upload_once(&client, &trace, &upload_url).await,
        };
        // Refused connections and HTTP errors must not create a busy retry loop.
        // Yield even on tiny successful responses from a nonconforming endpoint.
        tokio::time::sleep(if succeeded {
            Duration::from_millis(25)
        } else {
            RETRY_DELAY
        })
        .await;
    }
}

async fn download_once(client: &reqwest::Client, trace: &SharedTrace, url: &str) -> bool {
    let Ok(response) = client.get(url).send().await else {
        return false;
    };
    if !response.status().is_success() {
        return false;
    }
    let mut response = response;
    let mut progressed = false;
    while let Ok(Some(chunk)) = response.chunk().await {
        progressed |= !chunk.is_empty();
        with_trace(trace, |trace| trace.record(chunk.len(), 0));
    }
    progressed
}

async fn upload_once(client: &reqwest::Client, trace: &SharedTrace, url: &str) -> bool {
    let request = with_trace(trace, |trace| {
        trace.next_request += 1;
        trace.next_request
    });
    let stream_trace = trace.clone();
    let body = futures_util::stream::unfold(UPLOAD_BYTES, move |remaining| {
        let trace = stream_trace.clone();
        async move {
            if remaining == 0 {
                return None;
            }
            let bytes = remaining.min(UPLOAD_CHUNK_BYTES);
            // Record streamed body progress, rather than a pending connect.
            with_trace(&trace, |trace| {
                trace.record(bytes, request);
                if remaining == bytes {
                    trace.completed_upload_bodies.insert(request);
                }
            });
            Some((Ok::<_, std::io::Error>(vec![0u8; bytes]), remaining - bytes))
        }
    });
    let response = client
        .post(url)
        .header(reqwest::header::CONTENT_LENGTH, UPLOAD_BYTES)
        .body(reqwest::Body::wrap_stream(body))
        .send()
        .await;
    if response.is_ok_and(|response| response.status().is_success())
        && with_trace(trace, |trace| {
            trace.completed_upload_bodies.contains(&request)
        })
    {
        with_trace(trace, |trace| {
            trace.accepted_uploads.insert(request);
        });
        true
    } else {
        false
    }
}

fn median(times: &[f64]) -> Option<f64> {
    let mut sorted: Vec<_> = times
        .iter()
        .copied()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .collect();
    if sorted.is_empty() {
        return None;
    }
    sorted.sort_by(f64::total_cmp);
    let middle = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some((sorted[middle - 1] + sorted[middle]) / 2.0)
    } else {
        Some(sorted[middle])
    }
}

fn grade_delta(delta_ms: f64) -> &'static str {
    if delta_ms < 5.0 {
        "A+"
    } else if delta_ms < 30.0 {
        "A"
    } else if delta_ms < 60.0 {
        "B"
    } else if delta_ms < 200.0 {
        "C"
    } else if delta_ms < 400.0 {
        "D"
    } else {
        "F"
    }
}

fn grade_rank(grade: &str) -> u8 {
    match grade {
        "A+" => 0,
        "A" => 1,
        "B" => 2,
        "C" => 3,
        "D" => 4,
        _ => 5,
    }
}

fn worse_grade<'a>(a: &'a str, b: &'a str) -> &'a str {
    if grade_rank(a) >= grade_rank(b) {
        a
    } else {
        b
    }
}

fn describe(grade: &str) -> &'static str {
    match grade {
        "A+" | "A" => "Excellent - minimal observed bufferbloat",
        "B" => "Good - minor observed bufferbloat",
        "C" => "Fair - moderate observed bufferbloat",
        "D" => "Poor - significant observed bufferbloat",
        _ => "Severe observed bufferbloat",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn idle() -> PingStats {
        ping::parse_ping("Reply from 1.1.1.1: time=10ms\nReply from 1.1.1.1: time=10ms\nReply from 1.1.1.1: time=10ms\n3 packets transmitted, 3 received, 0% packet loss", 3)
    }

    fn measured(latency: f64) -> LoadedPhase {
        LoadedPhase {
            evidence: LoadEvidence::Measured,
            times_ms: vec![latency; 3],
            observed: 3,
            overlap_bytes: 100_000,
        }
    }

    #[test]
    fn grade_delta_boundaries() {
        for (delta, grade) in [
            (4.9, "A+"),
            (5.0, "A"),
            (29.9, "A"),
            (30.0, "B"),
            (59.9, "B"),
            (60.0, "C"),
            (199.9, "C"),
            (200.0, "D"),
            (399.9, "D"),
            (400.0, "F"),
        ] {
            assert_eq!(grade_delta(delta), grade);
        }
    }

    #[test]
    fn proper_median_averages_middle_pair() {
        assert_eq!(median(&[3.0, 1.0, 2.0]), Some(2.0));
        assert_eq!(median(&[20.0, 1.0, 10.0, 3.0]), Some(6.5));
        assert_eq!(median(&[]), None);
    }

    #[test]
    fn idle_only_and_failed_transfer_have_no_grade() {
        for reason in [
            LoadEvidence::SkippedFast,
            LoadEvidence::ByteBudget,
            LoadEvidence::NoVerifiedTransfer,
            LoadEvidence::TimedOut,
        ] {
            let result = build_result(
                &idle(),
                LoadedPhase::unavailable(reason),
                LoadedPhase::unavailable(reason),
            );
            assert_eq!(result.grade, None);
            assert_eq!(result.download_grade, None);
            assert_eq!(result.upload_grade, None);
            assert_eq!(
                serde_json::to_value(result).unwrap()["grade"],
                serde_json::Value::Null
            );
        }
    }

    #[test]
    fn partial_direction_never_assumes_missing_direction_is_a_plus() {
        let result = build_result(
            &idle(),
            measured(50.0),
            LoadedPhase::unavailable(LoadEvidence::NoVerifiedTransfer),
        );
        assert_eq!(result.measurement, BufferbloatEvidence::Partial);
        assert_eq!(result.download_grade.as_deref(), Some("B"));
        assert_eq!(result.upload_grade, None);
        assert_eq!(result.grade, None);
        let complete = build_result(&idle(), measured(50.0), measured(500.0));
        assert_eq!(complete.grade.as_deref(), Some("F"));
    }

    #[test]
    fn no_events_or_events_outside_sample_window_cannot_grade() {
        let mut trace = TransferTrace::default();
        for _ in 0..5 {
            trace.record(1_000_000, 0);
            trace.start_sample();
            trace.end_sample(Some(10.0));
        }
        let result = finish_phase(&trace, false);
        assert_eq!(result.evidence, LoadEvidence::NoVerifiedTransfer);
        assert_eq!(result.median(), None);
    }

    #[test]
    fn upload_requires_successful_acknowledgement_and_three_overlapping_samples() {
        let mut trace = TransferTrace::default();
        for _ in 0..3 {
            trace.start_sample();
            trace.record(100_000, 1);
            trace.end_sample(Some(20.0));
        }
        assert_eq!(finish_phase(&trace, false).median(), None);
        trace.accepted_uploads.insert(1);
        assert_eq!(finish_phase(&trace, false).median(), Some(20.0));
        trace.samples.pop();
        assert_eq!(finish_phase(&trace, false).median(), None);
    }

    #[test]
    fn sustained_high_throughput_keeps_qualifying_later_samples() {
        let mut trace = TransferTrace::default();
        for _ in 0..3 {
            trace.start_sample();
            for _ in 0..70_000 {
                trace.record(16_384, 0);
            }
            trace.end_sample(Some(5.0));
        }
        assert_eq!(
            finish_phase(&trace, false).overlap_bytes,
            3 * 70_000 * 16_384
        );
        assert_eq!(finish_phase(&trace, false).median(), Some(5.0));
        assert!(trace
            .samples
            .iter()
            .all(|sample| sample.transfers.len() == 1));
    }

    /// A real local HTTP fixture: failed requests must not become transfer
    /// evidence, and dropping a phase must stop its still-active HTTP traffic.
    async fn local_endpoint(
        status: u16,
        streaming: bool,
    ) -> (String, JoinSet<()>, Arc<std::sync::atomic::AtomicUsize>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let count = attempts.clone();
        let mut server = JoinSet::new();
        server.spawn(async move {
            let mut connections = JoinSet::new();
            loop {
                let (mut socket, _) = listener.accept().await.unwrap();
                count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                connections.spawn(async move {
                    let mut request = [0u8; 8192];
                    if socket.read(&mut request).await.unwrap_or(0) == 0 { return; }
                    let bytes = if streaming { 100_000_000 } else { 0 };
                    let headers = format!("HTTP/1.1 {status} Test\r\nContent-Length: {bytes}\r\nConnection: close\r\n\r\n");
                    if socket.write_all(headers.as_bytes()).await.is_err() { return; }
                    if streaming {
                        let chunk = vec![0u8; 64 * 1024];
                        loop {
                            if socket.write_all(&chunk).await.is_err() { break; }
                            tokio::time::sleep(Duration::from_millis(20)).await;
                        }
                    }
                });
            }
        });
        (url, server, attempts)
    }

    #[tokio::test]
    async fn http_failures_are_not_loaded_evidence_and_retry_is_bounded() {
        let (url, _server, attempts) = local_endpoint(503, false).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let trace = SharedTrace::default();
        with_trace(&trace, TransferTrace::start_sample);
        assert!(!download_once(&client, &trace, &url).await);
        assert!(!upload_once(&client, &trace, &url).await);
        assert!(with_trace(&trace, |trace| trace
            .accepted_uploads
            .is_empty()));
        assert_eq!(
            with_trace(&trace, |trace| trace.overlap_bytes(&trace.samples[0])),
            0
        );

        let mut owner = JoinSet::new();
        owner.spawn(generate_load(
            client,
            Load::Download,
            trace,
            url.clone(),
            url,
        ));
        let before = attempts.load(std::sync::atomic::Ordering::SeqCst);
        tokio::time::sleep(Duration::from_millis(100)).await;
        owner.abort_all();
        while owner.join_next().await.is_some() {}
        let after = attempts.load(std::sync::atomic::Ordering::SeqCst);
        assert!(
            after - before <= 2,
            "failed endpoint was retried in a busy loop"
        );
    }

    #[tokio::test]
    async fn dropped_phase_owner_stops_real_download_progress() {
        let (url, _server, _) = local_endpoint(200, true).await;
        let client = reqwest::Client::builder().no_proxy().build().unwrap();
        let trace = SharedTrace::default();
        with_trace(&trace, TransferTrace::start_sample);
        let mut owner = JoinSet::new();
        owner.spawn(generate_load(
            client,
            Load::Download,
            trace.clone(),
            url.clone(),
            url,
        ));
        tokio::time::timeout(Duration::from_secs(2), async {
            while with_trace(&trace, |trace| trace.overlap_bytes(&trace.samples[0]) == 0) {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .expect("local transfer should make progress");
        drop(owner);
        tokio::time::sleep(Duration::from_millis(25)).await;
        let stopped = with_trace(&trace, |trace| trace.overlap_bytes(&trace.samples[0]));
        tokio::time::sleep(Duration::from_millis(75)).await;
        assert_eq!(
            with_trace(&trace, |trace| trace.overlap_bytes(&trace.samples[0])),
            stopped
        );
    }
}
