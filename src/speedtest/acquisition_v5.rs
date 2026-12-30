//! Receiver-accounted acquisition. All transfer futures are owned by the current
//! direction; dropping one cancels its HTTP requests and WebSockets.
use super::{
    measurement_v5::{CounterPoint, MeasurementTrace},
    measurement_v6::{Trace, CONTRACT},
};
use futures_util::{future::join_all, SinkExt, StreamExt};
use rand::RngCore;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::{Duration, Instant};
use tokio_tungstenite::tungstenite::{client::IntoClientRequest, Message};

struct Accounting {
    used: u64,
    reserved: u64,
    end: u64,
    reason: String,
}
pub struct RunBudget {
    pub started: Instant,
    pub limit: u64,
    cap: Duration,
    cancel: Arc<AtomicBool>,
    state: Mutex<Accounting>,
}
impl RunBudget {
    pub fn stop(&self, reason: &str) {
        let mut state = self.state.lock().unwrap();
        if state.reason == "complete" {
            state.reason = reason.into();
        }
    }
    pub fn new(limit: u64, cap: Duration, cancel: Arc<AtomicBool>) -> Self {
        Self {
            started: Instant::now(),
            limit,
            cap,
            cancel,
            state: Mutex::new(Accounting {
                used: 0,
                reserved: 0,
                end: limit,
                reason: "complete".into(),
            }),
        }
    }
    pub fn stopped(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        if state.reason == "complete" {
            if self.cancel.load(Ordering::Relaxed) {
                state.reason = "cancelled".into();
            } else if self.started.elapsed() >= self.cap {
                state.reason = "time-limit".into();
            }
        }
        state.reason != "complete"
    }
    pub fn reason(&self) -> String {
        self.stopped();
        self.state.lock().unwrap().reason.clone()
    }
    pub fn used(&self) -> u64 {
        self.state.lock().unwrap().used
    }
    pub async fn wait_stopped(&self) {
        while !self.stopped() {
            tokio::time::sleep(
                Duration::from_millis(25).min(self.cap.saturating_sub(self.started.elapsed())),
            )
            .await;
        }
    }
    // Jobs run sequentially. Reservations are released by RAII before the next job.
    fn allocate(&self, allowance: u64) {
        let mut s = self.state.lock().unwrap();
        debug_assert_eq!(s.reserved, 0);
        s.end = self.limit.min(s.used.saturating_add(allowance));
    }
    fn spent(&self) -> bool {
        let s = self.state.lock().unwrap();
        s.used >= s.end
    }
    // An offered upload counts immediately, but pending receipts may still arrive.
    fn dispatch(&self, n: u64) {
        let mut s = self.state.lock().unwrap();
        s.reserved -= n;
        s.used += n;
    }
    fn reserve(&self, wanted: u64) -> u64 {
        if self.stopped() {
            return 0;
        }
        let mut s = self.state.lock().unwrap();
        let n = wanted.min(s.end.saturating_sub(s.used).saturating_sub(s.reserved));
        s.reserved += n;

        n
    }
    fn release(&self, n: u64) {
        let mut s = self.state.lock().unwrap();
        s.reserved = s.reserved.saturating_sub(n);
    }
    fn consume(&self, n: u64, reservation: u64) {
        let mut s = self.state.lock().unwrap();
        s.reserved = s.reserved.saturating_sub(reservation);
        s.used += n;
        if s.used >= self.limit && s.reason == "complete" {
            s.reason = "byte-limit".into();
        }
    }
}

struct Reservation<'a> {
    budget: &'a RunBudget,
    remaining: u64,
}
impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        self.budget.release(self.remaining);
    }
}

pub fn client() -> Result<reqwest::Client, reqwest::Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(8))
        .timeout(Duration::from_secs(30))
        .pool_max_idle_per_host(4)
        .redirect(reqwest::redirect::Policy::none())
        .http2_adaptive_window(true)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .build()
}

fn synthetic_payload(size: usize) -> Vec<u8> {
    let mut bytes = vec![0; size];
    rand::thread_rng().fill_bytes(&mut bytes);
    bytes
}

// A discovery document is small. Apply the same limit to declared and streamed bodies.
async fn discovery_json(mut response: reqwest::Response) -> Result<serde_json::Value, String> {
    const MAX: usize = 256 * 1024;
    if response.content_length().is_some_and(|n| n > MAX as u64) {
        return Err("Oversized discovery response".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "Discovery failed")? {
        if chunk.len() > MAX - body.len() {
            return Err("Oversized discovery response".into());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "Invalid discovery response".into())
}

pub async fn locate(
    provider: &str,
    duration_ms: u64,
    client: &reqwest::Client,
) -> Result<(String, String, String), String> {
    let path = if provider == "msak" {
        "msak/throughput1"
    } else {
        "ndt/ndt7"
    };
    let response = client
        .get(format!(
            "https://locate.measurementlab.net/v2/nearest/{path}"
        ))
        .timeout(Duration::from_secs(8))
        .send()
        .await
        .map_err(|_| "M-Lab discovery failed".to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "M-Lab discovery HTTP {}",
            response.status().as_u16()
        ));
    }
    let body = discovery_json(response).await?;
    let entry = &body["results"][0];
    let protocol = if provider == "msak" {
        "throughput/v1"
    } else {
        "ndt/v7"
    };
    let build = |direction: &str| -> Result<String, String> {
        let raw = entry["urls"][format!("wss:///{protocol}/{direction}")]
            .as_str()
            .ok_or("No secure M-Lab endpoint")?;
        let mut url = url::Url::parse(raw).map_err(|_| "Invalid M-Lab endpoint")?;
        if url.scheme() != "wss"
            || !url
                .host_str()
                .is_some_and(|h| h.ends_with(".measurement-lab.org"))
        {
            return Err("Secure M-Lab transport required".into());
        }
        if provider == "msak" {
            url.query_pairs_mut()
                .append_pair("streams", "2")
                .append_pair("duration", &duration_ms.min(25000).to_string());
        }
        url.query_pairs_mut()
            .append_pair("client_name", "speedqx")
            .append_pair("client_version", &CONTRACT.version);
        Ok(url.into())
    };
    Ok((
        entry["machine"].as_str().unwrap_or("M-Lab").into(),
        build("download")?,
        build("upload")?,
    ))
}

/// The same existing endpoints and bounded two-at-a-time selection as the web engine.
pub async fn locate_supplementary(
    provider: &str,
    client: &reqwest::Client,
) -> Result<(String, String, String), String> {
    if provider == "cachefly" {
        return Ok((
            "CacheFly".into(),
            "https://cachefly.cachefly.net/100mb.test".into(),
            String::new(),
        ));
    }
    if provider == "fastcom" {
        let response = client
            .get("https://speedqx.com/api/fastcom-targets")
            .timeout(Duration::from_secs(8))
            .send()
            .await
            .map_err(|_| "Existing fast.com relay unavailable")?;
        if !response.status().is_success() {
            return Err(format!("fast.com relay HTTP {}", response.status()));
        }
        let body = discovery_json(response).await?;
        let target = body["targets"][0].as_str().ok_or("No Netflix target")?;
        let url = url::Url::parse(target).map_err(|_| "Invalid Netflix target")?;
        if url.scheme() != "https"
            || !url.host_str().unwrap_or("").ends_with(".nflxvideo.net")
            || !url.path().contains("/range/")
        {
            return Err("No validated Netflix target".into());
        }
        return Ok((
            url.host_str().unwrap_or("Netflix").into(),
            target.into(),
            String::new(),
        ));
    }
    let candidates: Vec<String> = if provider == "librespeed" {
        ["nyc", "fra", "lon", "atl", "la"]
            .iter()
            .map(|pop| format!("https://{pop}.speedtest.clouvider.net/backend/empty.php?cors=true"))
            .collect()
    } else {
        [
            "nj-us",
            "lax-ca-us",
            "fra-de",
            "sgp",
            "syd-au",
            "tyo-jp",
            "ams-nl",
            "lon-gb",
        ]
        .iter()
        .map(|pop| format!("https://{pop}-ping.vultr.com/vultr.com.100MB.bin"))
        .collect()
    };
    let mut best: Option<(String, Duration)> = None;
    for pair in candidates.chunks(2) {
        for outcome in join_all(pair.iter().map(|url| async move {
            let start = Instant::now();
            let response = client
                .head(url)
                .timeout(Duration::from_millis(1500))
                .send()
                .await
                .ok()?;
            response
                .status()
                .is_success()
                .then(|| (url.clone(), start.elapsed()))
        }))
        .await
        .into_iter()
        .flatten()
        {
            if best.as_ref().is_none_or(|b| outcome.1 < b.1) {
                best = Some(outcome);
            }
        }
    }
    let (target, _) = best.ok_or("No readable public endpoint")?;
    let machine = url::Url::parse(&target)
        .map_err(|_| "Invalid endpoint")?
        .host_str()
        .unwrap_or(provider)
        .to_owned();
    Ok(if provider == "librespeed" {
        (machine, target.replace("empty.php", "garbage.php"), target)
    } else {
        (machine, target, String::new())
    })
}

fn valid_range(resp: &reqwest::Response, n: u64) -> bool {
    if resp.status().as_u16() != 206 {
        return false;
    }
    let Some(value) = resp.headers().get("content-range") else {
        return resp.content_length() == Some(n);
    };
    let Some((prefix, total)) = value.to_str().ok().and_then(|s| s.split_once('/')) else {
        return false;
    };
    prefix.eq_ignore_ascii_case(&format!("bytes 0-{}", n - 1))
        && (total == "*" || total.parse::<u64>().is_ok_and(|v| v >= n))
}

fn next_upload(n: u64, elapsed: f64, floor: f64, parallel: bool) -> u64 {
    let latency = floor.min(600.);
    let target = (latency * if parallel { 1.35 } else { 3. }).clamp(250., 1000.);
    ((n as f64 * target / (elapsed - latency).max(1.)).round() as u64)
        .max(1024)
        .min(n * 2)
        .min(CONTRACT.max_request_bytes)
}

#[derive(Default)]
struct LaneStats {
    offered: AtomicU64,
    confirmed: AtomicU64,
    at: Mutex<Option<Instant>>,
    rtt: Mutex<Option<f64>>,
}
impl LaneStats {
    fn confirm(&self, n: u64) {
        self.confirmed.fetch_add(n, Ordering::Relaxed);
        *self.at.lock().unwrap() = Some(Instant::now());
    }
}
struct Lane<'a> {
    provider: &'a str,
    endpoint: &'a str,
    upload: bool,
    budget: &'a RunBudget,
    stats: &'a LaneStats,
}
async fn http_lane(
    lane: &Lane<'_>,
    client: &reqwest::Client,
    baseline: f64,
    parallel: bool,
    index: usize,
    payload: &[u8],
) -> Result<(), String> {
    let (upload, endpoint, budget, stats) = (lane.upload, lane.endpoint, lane.budget, lane.stats);
    if upload && parallel && index > 0 {
        tokio::time::sleep(Duration::from_secs_f64(
            index as f64 * (baseline / 4.).min(100.) / 1000.,
        ))
        .await;
    }
    let mut size = if !upload {
        1_000_000
    } else if parallel {
        32768
    } else {
        8192
    };
    let libre = lane.provider == "librespeed";
    let ranged = matches!(lane.provider, "cachefly" | "vultr");
    let mut floor = if baseline > 0. {
        baseline
    } else {
        f64::INFINITY
    };
    while !budget.stopped() {
        let wanted = match (libre, upload) {
            (true, false) => (size / 1_048_576).max(1) * 1_048_576,
            (true, true) => size.min(CONTRACT.clouvider_upload_max_bytes),
            _ => size,
        };
        let allocation = budget.reserve(wanted);
        if allocation == 0 {
            break;
        }
        let mut reservation = Reservation {
            budget,
            remaining: allocation,
        };
        if libre && !upload && !allocation.is_multiple_of(1_048_576) {
            break;
        }
        let started = Instant::now();
        let mut url = url::Url::parse(endpoint).expect("Static HTTP endpoint");
        url.query_pairs_mut()
            .append_pair("sqx", &budget.started.elapsed().as_nanos().to_string());
        if !upload {
            if libre {
                url.query_pairs_mut()
                    .append_pair("ckSize", &(allocation / 1_048_576).to_string());
            } else if lane.provider == "fastcom" {
                let path = url.path().to_owned();
                if let Some((prefix, rest)) = path.split_once("/range/") {
                    let suffix = rest
                        .split_once('/')
                        .map(|(_, s)| format!("/{s}"))
                        .unwrap_or_default();
                    url.set_path(&format!("{prefix}/range/0-{}{suffix}", allocation - 1));
                }
            } else if !ranged {
                url.query_pairs_mut()
                    .append_pair("bytes", &allocation.to_string());
            }
        }

        let request = if upload {
            budget.dispatch(allocation);
            stats.offered.fetch_add(allocation, Ordering::Relaxed);
            reservation.remaining = 0;
            client
                .post(url)
                .body(payload[..allocation as usize].to_vec())
        } else if ranged {
            client
                .get(url)
                .header("Range", format!("bytes=0-{}", allocation - 1))
        } else {
            client.get(url)
        };
        let mut response = request
            .header("Cache-Control", "no-store")
            .send()
            .await
            .map_err(|_| "Transfer failed")?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        let html = response.headers().get("content-type").is_some_and(|s| {
            s.to_str()
                .unwrap_or("")
                .to_ascii_lowercase()
                .contains("text/html")
        });
        if upload {
            if !matches!(status.as_u16(), 200 | 204)
                || response.content_length().unwrap_or(0) > 4096
            {
                return Err("Unexpected upload response".into());
            }
            let mut count = 0;
            while let Some(chunk) = response.chunk().await.map_err(|_| "Transfer failed")? {
                count += chunk.len();
                if count > 4096 || (html && count > 0) {
                    return Err("Unexpected upload response".into());
                }
            }
            stats.confirm(allocation);
        } else {
            if ranged || (lane.provider == "fastcom" && status.as_u16() == 206) {
                if !valid_range(&response, allocation) {
                    return Err("Unverified byte range".into());
                }
            } else if status.as_u16() != 200 {
                return Err("Unexpected download status".into());
            }
            if html
                || response.content_length().is_some_and(|n| n != allocation)
                || response
                    .headers()
                    .get("content-encoding")
                    .is_some_and(|s| s != "identity")
            {
                return Err("Unexpected download response".into());
            }
            while let Some(chunk) = response.chunk().await.map_err(|_| "Transfer failed")? {
                let n = chunk.len() as u64;
                let reserved = n.min(reservation.remaining);
                budget.consume(n, reserved);
                reservation.remaining -= reserved;
                if n > reserved {
                    return Err("Oversized body".into());
                }
                if n > 0 {
                    stats.confirm(n);
                }
                if budget.stopped() {
                    break;
                }
            }
            if reservation.remaining > 0 && !budget.stopped() {
                return Err("Truncated response".into());
            }
        }
        let elapsed = (started.elapsed().as_secs_f64() * 1000.).max(1.);
        floor = floor.min(elapsed);
        size = if upload {
            next_upload(allocation, elapsed, floor, parallel)
        } else {
            ((allocation as f64 * 2000. / elapsed).round() as u64)
                .min(allocation * 2)
                .clamp(64000, CONTRACT.max_request_bytes)
        };
    }
    Ok(())
}
async fn websocket_lane(
    lane: &Lane<'_>,
    payload: &[u8],
    start: Instant,
    duration: Duration,
) -> Result<(), String> {
    let (provider, endpoint, upload, budget, stats) = (
        lane.provider,
        lane.endpoint,
        lane.upload,
        lane.budget,
        lane.stats,
    );
    // Discovery is cached across passes. A Quick recheck is shorter than its base pass.
    let mut endpoint = url::Url::parse(endpoint).map_err(|_| "Invalid socket endpoint")?;
    if provider == "msak" {
        let duration_ms = duration.as_millis().min(25000);
        let pairs: Vec<_> = endpoint
            .query_pairs()
            .filter(|(k, _)| k != "duration")
            .map(|(k, v)| (k.into_owned(), v.into_owned()))
            .collect();
        endpoint
            .query_pairs_mut()
            .clear()
            .extend_pairs(pairs)
            .append_pair("duration", &duration_ms.to_string());
    }
    let mut request = endpoint
        .as_str()
        .into_client_request()
        .map_err(|_| "Invalid socket endpoint")?;
    request.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        if provider == "msak" {
            "net.measurementlab.throughput.v1"
        } else {
            "net.measurementlab.ndt.v7"
        }
        .parse()
        .unwrap(),
    );

    let (socket, _) = tokio::time::timeout(
        Duration::from_secs(8),
        tokio_tungstenite::connect_async_with_config(
            request,
            Some(tokio_tungstenite::tungstenite::protocol::WebSocketConfig {
                max_message_size: Some(1 << 24),
                max_frame_size: Some(1 << 24),
                ..Default::default()
            }),
            false,
        ),
    )
    .await
    .map_err(|_| "Transfer failed")?
    .map_err(|e| match e {
        tokio_tungstenite::tungstenite::Error::Http(r) if r.status().as_u16() == 429 => "HTTP 429",
        _ => "Transfer failed",
    })?;
    let (mut sender, mut receiver) = socket.split();
    let read = async {
        let mut last = 0;
        let mut last_time = None;
        while let Some(message) = receiver.next().await {
            match message.map_err(|_| "Transfer failed")? {
                Message::Binary(bytes) if !upload && !bytes.is_empty() => {
                    let n = bytes.len() as u64;
                    stats.confirm(n);
                    budget.consume(n, 0);
                    if budget.spent() {
                        break;
                    }
                }
                Message::Text(text) => {
                    let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) else {
                        continue;
                    };
                    if let Some(rtt) = value["TCPInfo"]["MinRTT"]
                        .as_f64()
                        .filter(|v| v.is_finite() && *v > 0.)
                    {
                        let mut min = stats.rtt.lock().unwrap();
                        *min = Some(min.unwrap_or(f64::INFINITY).min(rtt / 1000.));
                    }
                    if !upload {
                        continue;
                    }
                    let (raw, stamp) = if provider == "msak" {
                        (
                            value.pointer("/Application/BytesReceived"),
                            value.get("ElapsedTime"),
                        )
                    } else {
                        (
                            value.pointer("/AppInfo/NumBytes"),
                            value.pointer("/AppInfo/ElapsedTime"),
                        )
                    };
                    let Some(raw) = raw else { continue };
                    let bad = "Invalid or reset measurement counters";
                    let bytes = raw.as_u64().ok_or(bad)?;
                    let sent = stats.offered.load(Ordering::Relaxed);
                    if bytes < last || bytes > sent || bytes > 9_007_199_254_740_991 {
                        return Err(bad.into());
                    }
                    if let Some(time) = stamp {
                        let t = time
                            .as_f64()
                            .filter(|t| t.is_finite() && *t >= 0.)
                            .ok_or(bad)?;
                        if last_time.is_some_and(|prev| prev > t) {
                            return Err(bad.into());
                        }
                        if last_time == Some(t) {
                            continue;
                        }
                        last_time = Some(t);
                    }
                    stats.confirm(bytes - last);
                    last = bytes;
                    if budget.spent() && sent == bytes {
                        break;
                    }
                }
                Message::Close(_) => {
                    if !budget.stopped()
                        && duration.saturating_sub(start.elapsed()) > Duration::from_secs(1)
                    {
                        return Err("Premature socket close".into());
                    }
                    break;
                }
                _ => {}
            }
            if budget.stopped() {
                break;
            }
        }
        Ok::<(), String>(())
    };
    let write = async {
        if !upload {
            std::future::pending::<()>().await
        }
        let mut frame = 8192;
        while !budget.stopped() {
            let n = budget.reserve(frame);
            if n == 0 {
                if stats.offered.load(Ordering::Relaxed) == stats.confirmed.load(Ordering::Relaxed)
                {
                    return Ok(());
                }
                break;
            }
            budget.dispatch(n);
            let sent = stats.offered.fetch_add(n, Ordering::Relaxed) + n;
            sender
                .send(Message::Binary(payload[..n as usize].to_vec()))
                .await
                .map_err(|_| "Socket upload failed".to_string())?;
            if frame < 1_048_576 && sent >= 16 * frame {
                frame *= 2
            }
            tokio::task::yield_now().await;
        }
        // Keep receiving until every offered byte is acknowledged or time expires.
        std::future::pending::<Result<(), String>>().await
    };
    tokio::select! { r=read=>r, r=write=>r }
}

pub(crate) struct Transfer<'a> {
    pub provider: &'a str,
    pub endpoint: &'a str,
    pub direction: &'a str,
    pub duration: Duration,
    pub route: &'a str,
    pub pass: u8,
    pub purpose: &'a str,
    pub baseline: f64,
    pub allowance: u64,
}
pub(crate) async fn collect(
    job: Transfer<'_>,
    client: &reqwest::Client,
    budget: &RunBudget,
    progress: impl Fn(f64, Option<f64>),
) -> Trace {
    let Transfer {
        provider,
        endpoint,
        direction,
        duration,
        route,
        pass,
        purpose,
        baseline,
        allowance,
    } = job;
    budget.allocate(allowance);
    let upload = direction == "upload";
    let websocket = matches!(provider, "ndt7" | "msak");
    let parallel = upload
        && !websocket
        && baseline >= CONTRACT.parallel_upload_threshold_ms
        && allowance >= 131072;
    let streams = if provider == "ndt7" {
        1
    } else if parallel {
        4
    } else {
        2
    };
    let origin = url::Url::parse(endpoint)
        .expect("Validated endpoint")
        .origin()
        .ascii_serialization();
    let mut trace = Trace {
        raw: MeasurementTrace {
            provider: provider.into(),
            endpoint: origin,
            transport: if websocket { "websocket" } else { "https" }.into(),
            streams,
            direction: direction.into(),
            accounting: if !upload {
                "received"
            } else if websocket {
                "server-received"
            } else {
                "completed-request"
            }
            .into(),
            warmup_ms: CONTRACT.warmup_ms,
            points: vec![CounterPoint {
                t: 0.,
                bytes: 0,
                valid: true,
            }],
            stop_reason: "complete".into(),
            integrity_error: None,
            server_tcp_min_rtt_ms: None,
        },
        route: route.into(),
        pass,
        purpose: purpose.into(),
        confirmed_lanes: 0,
        offered_bytes: 0,
        max_gap_ms: 0.,
        report_age_ms: None,
        reason: None,
    };
    let payload = if upload {
        synthetic_payload(if websocket {
            1_048_576
        } else {
            CONTRACT.max_request_bytes as usize
        })
    } else {
        vec![]
    };
    let stats: Vec<_> = (0..streams).map(|_| LaneStats::default()).collect();
    let start = Instant::now();
    let lanes =
        futures_util::future::try_join_all(stats.iter().enumerate().map(|(index, stats)| {
            let lane = Lane {
                provider,
                endpoint,
                upload,
                budget,
                stats,
            };
            let payload = &payload;
            async move {
                if websocket {
                    websocket_lane(&lane, payload, start, duration).await
                } else {
                    http_lane(&lane, client, baseline, parallel, index, payload).await
                }
            }
        }));
    tokio::pin!(lanes);
    let mut tick = tokio::time::interval(Duration::from_millis(CONTRACT.sample_ms));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    tick.tick().await;
    let sample = |trace: &mut Trace| {
        let now = Instant::now();
        let t = now.duration_since(start).as_secs_f64() * 1000.;
        let gap = t - trace.raw.points.last().unwrap().t;
        if gap <= 0. {
            return;
        }
        trace.max_gap_ms = trace.max_gap_ms.max(gap);
        let age = stats
            .iter()
            .filter_map(|s| *s.at.lock().unwrap())
            .min()
            .map(|at| now.saturating_duration_since(at).as_secs_f64() * 1000.);
        trace.confirmed_lanes = stats
            .iter()
            .filter(|s| s.at.lock().unwrap().is_some())
            .count() as u32;
        let socket_upload = websocket && upload;
        if socket_upload && trace.confirmed_lanes == streams {
            trace.report_age_ms = age;
        }
        let valid = !socket_upload
            || trace
                .report_age_ms
                .is_some_and(|ms| ms <= CONTRACT.max_report_age_ms);
        let bytes = stats
            .iter()
            .map(|s| s.confirmed.load(Ordering::Relaxed))
            .sum();
        trace.raw.points.push(CounterPoint { t, bytes, valid });
    };
    let failure = loop {
        tokio::select! {
            result=&mut lanes=>break result.err(),
            _=budget.wait_stopped()=>break None,
            _=tokio::time::sleep_until(tokio::time::Instant::from_std(start+duration))=>break None,
            _=tick.tick()=>{
                if start.elapsed()>=duration || budget.stopped(){break None}
                sample(&mut trace);
                let live=if trace.confirmed_lanes>0{super::measurement_v6::preview(&trace.raw.points)}else{None};
                progress((start.elapsed().as_secs_f64()/duration.as_secs_f64()).min(1.),live);
            }
        }
    };
    sample(&mut trace);
    trace.offered_bytes = stats
        .iter()
        .map(|s| s.offered.load(Ordering::Relaxed))
        .sum();
    trace.raw.server_tcp_min_rtt_ms = stats
        .iter()
        .filter_map(|s| *s.rtt.lock().unwrap())
        .min_by(f64::total_cmp);
    if budget.used() >= budget.limit {
        budget.stop("byte-limit");
    }
    trace.raw.stop_reason = if let Some(error) = failure {
        if error == "Invalid or reset measurement counters" {
            trace.raw.integrity_error = Some(error.clone());
        }
        trace.reason = Some(error);
        "failed".into()
    } else if budget.stopped() {
        budget.reason()
    } else if budget.spent() {
        "byte-limit".into()
    } else {
        "complete".into()
    };
    if budget.reason() == "network-change" {
        trace.raw.points.last_mut().unwrap().valid = false;
    }
    trace
}

/// Compatibility entry for the v5 controlled acquisition harness.
pub async fn transfer<F: Fn(f64)>(
    provider: &str,
    endpoint: &str,
    direction: &str,
    duration: Duration,
    client: &reqwest::Client,
    budget: &RunBudget,
    progress: F,
) -> MeasurementTrace {
    collect(
        Transfer {
            provider,
            endpoint,
            direction,
            duration,
            route: provider,
            pass: 1,
            purpose: "base",
            baseline: 0.,
            allowance: budget.limit.saturating_sub(budget.used()),
        },
        client,
        budget,
        |pct, _| progress(pct),
    )
    .await
    .raw
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reservations_and_stop_reason_are_owned_by_the_run() {
        let budget = RunBudget::new(
            1000,
            Duration::from_secs(90),
            Arc::new(AtomicBool::new(false)),
        );
        assert_eq!(budget.reserve(700), 700);
        assert_eq!(budget.reserve(700), 300);
        assert_eq!(budget.reserve(1), 0);
        assert!(!budget.stopped());
        budget.consume(500, 500);
        budget.release(200);
        assert_eq!(budget.reserve(1000), 200);
        budget.consume(500, 500);
        budget.stop("cancelled");
        assert_eq!(budget.reason(), "byte-limit");
        assert_eq!(budget.used(), 1000);
    }

    #[expect(
        clippy::result_large_err,
        reason = "Tungstenite requires an HTTP error response"
    )]
    fn handshake(
        request: &tokio_tungstenite::tungstenite::handshake::server::Request,
        mut response: tokio_tungstenite::tungstenite::handshake::server::Response,
    ) -> Result<
        tokio_tungstenite::tungstenite::handshake::server::Response,
        tokio_tungstenite::tungstenite::handshake::server::ErrorResponse,
    > {
        response.headers_mut().insert(
            "Sec-WebSocket-Protocol",
            request.headers()["Sec-WebSocket-Protocol"].clone(),
        );
        Ok(response)
    }

    #[tokio::test]
    async fn early_socket_close_is_not_a_completed_pass() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("ws://{}/ndt/v7/download", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut ws = tokio_tungstenite::accept_hdr_async(tcp, handshake)
                .await
                .unwrap();
            ws.send(Message::Binary(vec![42; 1024])).await.unwrap();
            ws.close(None).await.unwrap();
        });
        let budget = RunBudget::new(
            100_000,
            Duration::from_secs(10),
            Arc::new(AtomicBool::new(false)),
        );
        let result = collect(
            Transfer {
                provider: "ndt7",
                endpoint: &endpoint,
                route: "loopback",
                direction: "download",
                pass: 1,
                purpose: "diagnostic",
                baseline: 0.,
                allowance: budget.limit,
                duration: Duration::from_secs(8),
            },
            &client().unwrap(),
            &budget,
            |_, _| {},
        )
        .await;
        server.await.unwrap();
        assert_eq!(result.confirmed_lanes, 1);
        assert_eq!(result.raw.stop_reason, "failed");
        assert_eq!(result.reason.as_deref(), Some("Premature socket close"));
    }

    #[tokio::test]
    async fn receiver_counter_reset_invalidates_the_socket_trace() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("ws://{}/ndt/v7/upload", listener.local_addr().unwrap());
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_hdr_async(tcp, handshake)
                .await
                .unwrap();
            socket
                .send(Message::Text(
                    r#"{"AppInfo":{"NumBytes":10000},"TCPInfo":{"MinRTT":12000}}"#.into(),
                ))
                .await
                .unwrap();
            socket
                .send(Message::Text(r#"{"AppInfo":{"NumBytes":5}}"#.into()))
                .await
                .unwrap();
            tokio::time::sleep(Duration::from_millis(100)).await;
        });
        let budget = RunBudget::new(
            500_000_000,
            Duration::from_secs(90),
            Arc::new(AtomicBool::new(false)),
        );
        let trace = transfer(
            "ndt7",
            &endpoint,
            "upload",
            Duration::from_secs(2),
            &client().unwrap(),
            &budget,
            |_| {},
        )
        .await;
        server.await.unwrap();
        assert_eq!(trace.server_tcp_min_rtt_ms, Some(12.0));
        assert_eq!(
            trace.integrity_error.as_deref(),
            Some("Invalid or reset measurement counters")
        );
        assert_eq!(
            super::super::measurement_v5::estimate_trace(&trace).qualification,
            "unavailable"
        );
    }

    #[tokio::test]
    async fn cancelled_connecting_transport_returns_a_partial_record_promptly() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("ws://{}/ndt", listener.local_addr().unwrap());
        let cancel = Arc::new(AtomicBool::new(false));
        let budget = RunBudget::new(500_000_000, Duration::from_secs(90), cancel.clone());
        let ending = async {
            tokio::time::sleep(Duration::from_millis(30)).await;
            cancel.store(true, Ordering::Relaxed);
        };
        let client = client().unwrap();
        let (trace, ()) = tokio::join!(
            transfer(
                "ndt7",
                &endpoint,
                "download",
                Duration::from_secs(10),
                &client,
                &budget,
                |_| {}
            ),
            ending
        );
        assert_eq!(trace.stop_reason, "cancelled");
        assert!(trace.points.last().unwrap().t < 2000.0);
        assert_eq!(trace.points.last().unwrap().bytes, 0);
    }
}
