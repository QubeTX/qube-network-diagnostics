//! SpeedQX 6.2 native Quick and Deep orchestration.
use super::{
    acquisition_v5::{self as transport, RunBudget, Transfer},
    latency_v6::{self, Latency, ProbeSet},
    measurement_v6::{measure, profile, score, Estimate, Trace, CONTRACT},
    plan_v6::{base, confirmations, transient, Job, DIRS},
    *,
};
use std::collections::{BTreeMap, VecDeque};

const REFERENCE: &str = "https://speed.cloudflare.com/__down?bytes=0";

// A UDP connect selects a route without sending a packet. Detect source-address
// transitions without running OS commands or changing the user's network.
async fn network_guard(budget: &RunBudget) {
    async fn source() -> Option<std::net::IpAddr> {
        let socket = tokio::net::UdpSocket::bind("0.0.0.0:0").await.ok()?;
        socket.connect("1.1.1.1:443").await.ok()?;
        Some(socket.local_addr().ok()?.ip())
    }
    let initial = source().await;
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if initial.is_some() && source().await != initial {
            budget.stop("network-change");
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementSummary {
    pub download: Estimate,
    pub upload: Estimate,
    pub consent: bool,
    pub jobs: Vec<Job>,
    pub probes: Vec<ProbeSet>,
    pub latency: Latency,
    pub primary_providers: BTreeMap<String, Vec<String>>,
    pub traces: Vec<Trace>,
    pub bytes_transferred: u64,
    pub budget_bytes: u64,
    pub byte_limit: u64,
    pub elapsed_ms: f64,
    pub stop_reason: String,
}
/// Raw first reference for existing JSON consumers. Matched measurements are in measurement.latency.
#[derive(Debug, Clone, Default, Serialize)]
pub struct HttpLatency {
    pub endpoint: String,
    pub idle: Vec<f64>,
    pub download: Vec<f64>,
    pub upload: Vec<f64>,
    pub failures: BTreeMap<String, u64>,
    pub attempts: BTreeMap<String, u64>,
}
fn phases(provider: &str) -> (Phase, Phase, Phase) {
    match provider {
        "msak" => (Phase::MsakDiscovery, Phase::MsakDownload, Phase::MsakUpload),
        "ndt7" => (Phase::Ndt7Discovery, Phase::Ndt7Download, Phase::Ndt7Upload),
        "librespeed" => (Phase::LsDiscovery, Phase::LsDownload, Phase::LsUpload),
        "cachefly" => (Phase::CfyLatency, Phase::CfyDownload, Phase::CfyDownload),
        "vultr" => (
            Phase::VultrDiscovery,
            Phase::VultrDownload,
            Phase::VultrDownload,
        ),
        "fastcom" => (Phase::FcDiscovery, Phase::FcDownload, Phase::FcUpload),
        _ => (Phase::CfLatency, Phase::CfDownload, Phase::CfUpload),
    }
}
type Endpoint = (String, String, String);
type Progress<'a> = dyn Fn(Phase, f64, Option<&Job>, Option<f64>) + Sync + 'a;
fn mlab(key: &str) -> bool {
    matches!(key, "msak" | "ndt7")
}

#[derive(Default)]
struct Session {
    deep: bool,
    consent: bool,
    targets: BTreeMap<String, Endpoint>,
    blocked: BTreeMap<String, String>,
    probes: Vec<ProbeSet>,
    jobs: Vec<Job>,
    traces: Vec<Trace>,
    warnings: Vec<String>,
}
impl Session {
    fn refuse(&mut self, key: &str, reason: &str) {
        self.blocked.insert(key.into(), reason.into());
        if mlab(key) && reason.contains("429") {
            for k in ["msak", "ndt7"] {
                self.blocked.insert(k.into(), "M-Lab HTTP 429".into());
            }
        }
        self.warnings.push(format!("{key}: {reason}"));
    }
    fn allowed(&self, key: &str) -> bool {
        !self.blocked.contains_key(key)
            && (!mlab(key) || self.consent)
            && !self.targets.get(key).is_some_and(|(host, _, _)| {
                self.probes
                    .iter()
                    .any(|r| r.reference == *host && r.limited)
            })
    }
    async fn discover(
        &mut self,
        key: &str,
        ms: u64,
        client: &reqwest::Client,
        budget: &RunBudget,
    ) -> bool {
        if !self.allowed(key) || budget.stopped() {
            return false;
        }
        if self.targets.contains_key(key) {
            return true;
        }
        let lookup = async {
            if mlab(key) {
                transport::locate(key, ms, client).await
            } else {
                transport::locate_supplementary(key, client).await
            }
        };
        let result = tokio::select! { value=lookup=>value,_=budget.wait_stopped()=>return false };
        match result {
            Ok(target) => {
                self.targets.insert(key.into(), target);
                true
            }
            Err(err) => {
                self.refuse(key, &err);
                false
            }
        }
    }
    fn allowance(&self, job: &Job, upcoming: &VecDeque<Job>, remaining: u64) -> u64 {
        let other = if job.direction == "download" {
            "upload"
        } else {
            "download"
        };
        if job.purpose == "base"
            && !self
                .traces
                .iter()
                .any(|t| t.raw.direction == other && measure(t).is_ok())
            && upcoming
                .iter()
                .any(|j| j.direction == other && self.allowed(&j.provider))
        {
            remaining - remaining.div_ceil(if other == "upload" { 4 } else { 2 })
        } else {
            remaining
        }
    }
    async fn execute(
        &mut self,
        mut job: Job,
        upcoming: &VecDeque<Job>,
        client: &reqwest::Client,
        budget: &RunBudget,
        progress: &Progress<'_>,
    ) {
        let key = job.provider.as_str();
        let (discover, dl, ul) = phases(key);
        let down = job.direction == "download";
        let phase = if down { dl } else { ul };
        if !self.targets.contains_key(key) {
            progress(discover, 0., Some(&job), None)
        }
        let left = budget.limit.saturating_sub(budget.used());
        let allowance = self.allowance(&job, upcoming, left);
        if !self.discover(key, job.duration_ms, client, budget).await {
            job.reason = Some(self.blocked.get(key).cloned().unwrap_or_else(|| {
                if budget.stopped() {
                    budget.reason()
                } else {
                    "HTTP 429".into()
                }
            }));
        } else if job.purpose != "base"
            && budget.started.elapsed() + Duration::from_millis(job.duration_ms)
                > Duration::from_millis(profile(self.deep).cap_ms)
        {
            job.reason = Some("Insufficient time".into());
        } else if allowance < 1024 {
            job.reason = Some("Insufficient data".into());
            budget.stop("byte-limit");
        } else {
            let (route, dl_url, ul_url) = &self.targets[key];
            let endpoint = if down { dl_url } else { ul_url };
            if endpoint.is_empty() {
                job.reason = Some("Direction unavailable".into());
                self.jobs.push(job);
                return;
            }
            let baseline = self
                .probes
                .iter()
                .find(|r| r.reference == *route)
                .map_or(0., ProbeSet::baseline);
            let request = Transfer {
                provider: key,
                endpoint,
                route,
                pass: job.pass,
                purpose: job.purpose,
                direction: &job.direction,
                allowance,
                baseline,
                duration: Duration::from_millis(job.duration_ms),
            };
            job.started_ms = Some(budget.started.elapsed().as_secs_f64() * 1000.);
            progress(phase, 0., Some(&job), None);
            let mut refs = self.probes.clone();
            let trace = {
                let transfer = transport::collect(request, client, budget, |pct, mbps| {
                    progress(phase, pct, Some(&job), mbps)
                });
                tokio::select! {
                    t=transfer=>t,
                    _=latency_v6::loaded(&mut refs,client,&job.direction), if job.purpose=="base"=>unreachable!(),
                }
            };
            job.ended_ms = Some(budget.started.elapsed().as_secs_f64() * 1000.);
            progress(phase, 1., Some(&job), None);
            if let Err(reason) = measure(&trace) {
                job.reason = Some(reason.into());
                if reason.contains("429") {
                    for r in &mut self.probes {
                        if r.reference == *route {
                            r.limited = true;
                        }
                    }
                    self.refuse(key, "HTTP 429");
                } else if mlab(key) && trace.raw.stop_reason == "failed" {
                    self.targets.remove(key);
                }
                for (r, new) in self.probes.iter_mut().zip(refs) {
                    r.limited |= new.limited
                }
            } else {
                self.probes = refs;
            }
            job.trace_index = Some(self.traces.len());
            self.traces.push(trace);
            if !budget.stopped() {
                tokio::select! {_=tokio::time::sleep(Duration::from_millis(200))=>{},_=budget.wait_stopped()=>{}}
            }
        }
        self.jobs.push(job);
    }
    async fn schedule(
        &mut self,
        config: &SpeedTestConfig,
        client: &reqwest::Client,
        budget: &RunBudget,
        progress: &Progress<'_>,
    ) {
        let policy = profile(self.deep);
        progress(Phase::LsDiscovery, 0., None, None);
        let libre = self
            .discover("librespeed", policy.direction_ms, client, budget)
            .await;
        if libre {
            self.probes
                .push(ProbeSet::new(&self.targets["librespeed"].2));
        }
        let second = self.consent
            && config.msak_enabled
            && self
                .discover("msak", policy.direction_ms, client, budget)
                .await;
        let mut sources = vec!["cloudflare"];
        if second {
            sources.push("msak")
        }
        if libre && (self.deep || !second) {
            sources.push("librespeed")
        }
        if self.deep {
            sources.extend(["cachefly", "vultr", "fastcom"])
        }
        if !self.consent {
            self.warnings
                .push("M-Lab omitted without publication consent (--accept-mlab)".into());
        }
        progress(Phase::CfLatency, 0., None, None);
        latency_v6::idle(&mut self.probes, policy.idle_count, client, budget, |pct| {
            progress(Phase::CfLatency, pct, None, None)
        })
        .await;
        let mut queue: VecDeque<_> = base(sources, self.deep, rand::random()).into();
        let primary = queue.len();
        if !self.deep && second && libre {
            queue.extend(base(vec!["librespeed"], false, false));
        }
        for i in 0..primary {
            if budget.stopped() {
                return;
            }
            let job = queue.pop_front().expect("base plan");
            self.execute(job, &queue, client, budget, progress).await;
            if i + 1 == primary {
                queue.retain(|j| score(&self.traces, &j.direction, false).contributors.len() < 2);
            }
        }
        while let Some(job) = queue.pop_front() {
            if budget.stopped() {
                return;
            }
            self.execute(job, &queue, client, budget, progress).await;
        }
        if self.deep {
            queue.extend(confirmations(&self.traces, true, &self.jobs));
            if self.consent && self.allowed("ndt7") {
                for d in DIRS {
                    queue.push_back(Job::new("ndt7", d, "diagnostic", 1, 10000));
                }
            }
        } else {
            for d in DIRS {
                if score(&self.traces, d, false).sustained_mbps.is_some() {
                    continue;
                }
                if let Some(j) = self.jobs.iter().find(|j| {
                    j.direction == d
                        && !mlab(&j.provider)
                        && self.allowed(&j.provider)
                        && transient(j.reason.as_deref())
                }) {
                    if budget.started.elapsed()
                        + Duration::from_millis((queue.len() as u64 + 1) * j.duration_ms)
                        <= Duration::from_millis(policy.cap_ms)
                    {
                        queue.push_back(Job::new(&j.provider, d, "base", 2, j.duration_ms));
                    }
                }
            }
        }
        while !budget.stopped() {
            let next = queue.pop_front().or_else(|| {
                if self.deep {
                    None
                } else {
                    confirmations(&self.traces, false, &self.jobs)
                        .into_iter()
                        .next()
                }
            });
            let Some(job) = next else { break };
            self.execute(job, &queue, client, budget, progress).await;
        }
    }
}

fn provider_result(
    provider: &str,
    session: &Session,
    download: &Estimate,
    upload: &Estimate,
) -> ProviderResult {
    let mut server = String::new();
    let mut summary = |d: &str, e: &Estimate| {
        let mut bytes = 0;
        let mut ms = 0.;
        for t in session.traces.iter().filter(|t| {
            t.raw.provider == provider && t.raw.direction == d && t.purpose != "confirm"
        }) {
            server.clone_from(&t.route);
            if let Ok(m) = measure(t) {
                bytes += m.bytes;
                ms += m.ms;
            }
        }
        let speed = if provider == "ndt7" {
            (ms > 0.).then(|| bytes as f64 * 0.008 / ms)
        } else {
            e.contributors
                .iter()
                .find(|c| c.provider == provider)
                .map(|c| c.mbps)
        };
        (speed, bytes, ms / 1000.)
    };
    let (dl, download_bytes, download_duration_s) = summary("download", download);
    let (ul, upload_bytes, upload_duration_s) = summary("upload", upload);
    let failed = dl.is_none() && ul.is_none();
    let error = if failed {
        session
            .jobs
            .iter()
            .filter(|j| j.provider == provider)
            .find_map(|j| j.reason.clone())
    } else {
        None
    };
    ProviderResult {
        provider: match provider {
            "msak" => "M-Lab MSAK",
            "ndt7" => "M-Lab NDT7",
            "librespeed" => "LibreSpeed",
            "cachefly" => "CacheFly",
            "vultr" => "Vultr",
            "fastcom" => "fast.com",
            _ => "Cloudflare",
        }
        .into(),
        server,
        location: None,
        ping_ms: None,
        jitter_ms: None,
        download_mbps: dl,
        upload_mbps: ul,
        download_bytes,
        upload_bytes,
        download_duration_s,
        upload_duration_s,
        packet_loss_pct: None,
        error,
        bandwidth_samples: None,
        availability: if failed {
            ProviderAvailability::Failed
        } else {
            ProviderAvailability::Ran
        },
        latency_stats: None,
        loaded_latency: None,
    }
}

pub async fn run<F>(
    config: SpeedTestConfig,
    progress: F,
    callback: Option<ProviderCompleteCallback>,
) -> SpeedTestResult
where
    F: Fn(Phase, f64) + Send + Sync + 'static,
{
    run_detailed(
        config,
        move |phase, pct, _, _| progress(phase, pct),
        callback,
    )
    .await
}
pub async fn run_detailed<F>(
    config: SpeedTestConfig,
    progress: F,
    callback: Option<ProviderCompleteCallback>,
) -> SpeedTestResult
where
    F: Fn(Phase, f64, Option<&Job>, Option<f64>) + Send + Sync + 'static,
{
    let deep = config.provider_set == ProviderSet::All;
    let policy = profile(deep);
    let budget = RunBudget::new(
        config.max_bytes.unwrap_or(policy.default_max_bytes),
        Duration::from_millis(policy.cap_ms),
        config.cancel.clone(),
    );
    let mut session = Session {
        deep,
        consent: config.mlab_consent,
        ..Default::default()
    };
    session.targets.insert(
        "cloudflare".into(),
        (
            "speed.cloudflare.com".into(),
            "https://speed.cloudflare.com/__down".into(),
            "https://speed.cloudflare.com/__up".into(),
        ),
    );
    session.probes.push(ProbeSet::new(REFERENCE));
    if budget.limit < 1024 {
        budget.stop("byte-limit");
    } else if let Ok(client) = transport::client() {
        tokio::select! {
            _=session.schedule(&config,&client,&budget,&progress)=>{},
            _=network_guard(&budget)=>unreachable!()
        }
    } else {
        session
            .warnings
            .push("Unable to initialize HTTP transport".into());
    }
    progress(Phase::Computing, 1., None, None);
    finish(session, &budget, callback)
}

fn finish(
    session: Session,
    budget: &RunBudget,
    callback: Option<ProviderCompleteCallback>,
) -> SpeedTestResult {
    let download = score(&session.traces, "download", session.deep);
    let upload = score(&session.traces, "upload", session.deep);
    let latency = latency_v6::score_probes(&session.probes);
    let mut providers: Vec<ProviderResult> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for job in &session.jobs {
        if seen.insert(&job.provider) {
            let result = provider_result(&job.provider, &session, &download, &upload);
            if let Some(ref cb) = callback {
                cb(&result);
            }
            providers.push(result);
        }
    }
    let aliases = |e: &Estimate| {
        e.contributors
            .iter()
            .map(|c| c.provider.clone())
            .collect::<Vec<_>>()
    };
    let primary_providers = [
        ("download".into(), aliases(&download)),
        ("upload".into(), aliases(&upload)),
    ]
    .into();
    let mut warnings = session.warnings;
    for (d, metric) in [("download", &download), ("upload", &upload)] {
        warnings.extend(metric.warnings.iter().map(|msg| format!("{d}: {msg}")));
    }
    if latency.jitter.is_none() {
        warnings.push("Insufficient idle samples for jitter".into());
    }
    let mut reason = budget.reason();
    if reason == "complete"
        && download.sustained_mbps.is_none()
        && upload.sustained_mbps.is_none()
        && latency.ping.is_none()
    {
        reason = "failed".into();
    }
    if reason != "complete" {
        warnings.push(format!("Run ended: {reason}"));
    }
    let legacy = session.probes.first().map(|r| HttpLatency {
        endpoint: r.url.clone(),
        idle: r.samples.idle.clone(),
        download: r.samples.download.clone(),
        upload: r.samples.upload.clone(),
        attempts: [
            ("idle".into(), r.attempts.idle as u64),
            ("download".into(), r.attempts.download as u64),
            ("upload".into(), r.attempts.upload as u64),
        ]
        .into(),
        failures: [
            ("idle".into(), r.failures.idle as u64),
            ("download".into(), r.failures.download as u64),
            ("upload".into(), r.failures.upload as u64),
        ]
        .into(),
    });
    let stats = legacy
        .as_ref()
        .and_then(|r| LatencyStats::from_rtts(&r.idle))
        .filter(|s| s.samples.len() >= CONTRACT.minimum_ping_samples);
    let elapsed = budget.started.elapsed().as_secs_f64();
    SpeedTestResult {
        methodology_version: &CONTRACT.version,
        platform: "cli",
        provider_set: if session.deep { "full" } else { "fast" },
        ping_ms: latency.ping,
        jitter_ms: latency.jitter,
        jitter_rfc3550: stats.as_ref().map(|s| s.jitter_rfc3550),
        download_mbps: download.sustained_mbps.unwrap_or(0.0),
        upload_mbps: upload.sustained_mbps.unwrap_or(0.0),
        packet_loss_pct: None,
        capacity: empty_direction(),
        consensus: empty_direction(),
        agreement: AgreementInfo {
            i2: None,
            band: statistics::AgreementBand::Insufficient,
        },
        upload_agreement: None,
        rpm: None,
        bufferbloat: None,
        latency_stats: stats,
        providers,
        duration_s: elapsed,
        stability: None,
        provider_divergence: None,
        confidence_intervals: None,
        merge_exclusions: vec![],

        measurement: Some(MeasurementSummary {
            download,
            upload,
            primary_providers,
            consent: session.consent,
            jobs: session.jobs,
            probes: session.probes,
            latency,
            bytes_transferred: session
                .traces
                .iter()
                .filter_map(|t| t.raw.points.last())
                .map(|p| p.bytes)
                .sum(),
            traces: session.traces,
            budget_bytes: budget.used(),
            byte_limit: budget.limit,
            elapsed_ms: elapsed * 1000.,
            stop_reason: reason,
        }),
        http_latency: legacy,
        warnings,
    }
}

#[cfg(test)]
#[path = "tests_v6.rs"]
mod tests;
