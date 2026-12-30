use super::super::measurement_v5::CounterPoint;
use super::super::measurement_v6::preview;
use super::*;
use std::sync::atomic::AtomicBool;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

fn budget(bytes: u64) -> RunBudget {
    RunBudget::new(
        bytes,
        Duration::from_secs(90),
        Arc::new(AtomicBool::new(false)),
    )
}

/// Pace two independent HTTP lanes per provider. Every address is loopback.
/// GET probes have no body. POST confirmation follows the final payload byte.
async fn receiver(mut socket: tokio::net::TcpStream) -> std::io::Result<()> {
    let mut input = BufReader::new(&mut socket);
    let mut header = String::new();
    input.read_line(&mut header).await?;
    let Some(path) = header.split_whitespace().nth(1) else {
        return Ok(());
    };
    let url = url::Url::parse(&format!("http://localhost{path}")).unwrap();
    let delay = if url.path() == "/cf" { 20 } else { 10 };
    let mut len = 0;
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).await? == 0 || line == "\r\n" {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
            len = v.trim().parse::<usize>().unwrap();
        }
    }
    if len > 0 {
        let mut data = vec![0; len];
        input.read_exact(&mut data).await?;
        tokio::time::sleep(Duration::from_micros(len as u64 * delay / 10)).await;
    }
    let mut n = url
        .query_pairs()
        .find_map(|(k, v)| match &*k {
            "ckSize" => Some(v.parse::<usize>().unwrap() * 1048576),
            "bytes" => Some(v.parse::<usize>().unwrap()),
            _ => None,
        })
        .unwrap_or(0);
    socket
        .write_all(
            format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {n}\r\n\r\n")
                .as_bytes(),
        )
        .await?;
    let chunk = [0u8; 10000];
    while n > 0 {
        tokio::time::sleep(Duration::from_millis(delay)).await;
        let count = n.min(chunk.len());
        socket.write_all(&chunk[..count]).await?;
        n -= count;
    }
    Ok(())
}
async fn server() -> (u16, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(receiver(socket));
        }
    });
    (port, handle)
}
#[tokio::test]
#[ignore = "real-time loopback qualification, about 75 seconds"]
async fn quick_two_shaped_local_receivers() {
    let (port, task) = server().await;
    let cf = format!("http://127.0.0.1:{port}/cf");
    let libre = format!("http://localhost:{port}/libre");
    let mut session = Session::default();
    session.targets.insert(
        "cloudflare".into(),
        ("127.0.0.1".into(), cf.clone(), cf.clone()),
    );
    session.targets.insert(
        "librespeed".into(),
        ("localhost".into(), libre.clone(), libre),
    );
    session.probes.push(ProbeSet::new(&cf));
    let budget = budget(500_000_000);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    session
        .schedule(
            &SpeedTestConfig::default(),
            &client,
            &budget,
            &|_, _, _, _| {},
        )
        .await;
    task.abort();
    let result = finish(session, &budget, None);
    println!(
        "{}",
        super::super::display::render_results(&result, false, false)
    );
    let m = result.measurement.unwrap();
    assert_eq!(m.stop_reason, "complete");
    assert_eq!(m.latency.references.len(), 2);
    assert!(m.latency.jitter.is_some());
    assert!(m.latency.download.delta.is_some() && m.latency.upload.delta.is_some());
    assert_eq!(
        m.budget_bytes,
        m.traces
            .iter()
            .map(|t| if t.raw.direction == "upload" {
                t.offered_bytes
            } else {
                t.raw.points.last().unwrap().bytes
            })
            .sum::<u64>()
    );
    for e in [&m.download, &m.upload] {
        assert_eq!(e.contributors.len(), 2);
        assert!(e.sustained_mbps.is_some_and(|v| (8.0..14.5).contains(&v)));
        assert!(e.variable);
    }
    for direction in DIRS {
        for source in ["cloudflare", "librespeed"] {
            assert!(m
                .traces
                .iter()
                .any(|t| t.raw.provider == source && t.raw.direction == direction && t.pass == 2));
        }
    }
    assert!(!m.jobs.iter().any(|j| mlab(&j.provider)));
}

fn trace(provider: &str, d: &str, pass: u8, rate: f64) -> Trace {
    let socket = mlab(provider);
    serde_json::from_value(serde_json::json!({
        "provider":provider, "direction":d, "pass":pass, "purpose":if pass==1{"base"}else{"confirm"},
        "route":provider, "endpoint":"https://local.test", "transport":if socket{"websocket"}else{"https"},
        "streams":2,"warmupMs":2000,"accounting":if d=="download"{"received"}else if socket{"server-received"}else{"completed-request"},
        "stopReason":"complete","confirmedLanes":2,"maxGapMs":500,"offeredBytes":0,
        "points":(0..=16).map(|i|serde_json::json!({"t":i*500,"bytes":(rate*62500.*i as f64).round() as u64})).collect::<Vec<_>>()
    })).unwrap()
}
fn download(key: &str, pass: u8, rate: f64) -> Trace {
    trace(key, "download", pass, rate)
}

#[test]
fn recorded_dispute_requires_both_routes_in_both_directions() {
    let mut rows = vec![
        download("cloudflare", 1, 1.682642),
        trace("cloudflare", "upload", 1, 5.069675),
        download("msak", 1, 3.40143),
        trace("msak", "upload", 1, 95.89775),
    ];
    let initial = score(&rows, "download", false);
    assert!((initial.sustained_mbps.unwrap() - 2.542036).abs() < 0.00001);
    let plan = confirmations(&rows, false, &[]);
    let order: Vec<_> = plan
        .iter()
        .map(|j| (j.provider.as_str(), j.direction.as_str(), j.pass))
        .collect();
    assert_eq!(
        order,
        [
            ("cloudflare", "download", 2),
            ("msak", "download", 2),
            ("cloudflare", "upload", 2),
            ("msak", "upload", 2)
        ]
    );
    rows.extend([
        download("msak", 2, 117.391599),
        trace("msak", "upload", 2, 113.193384),
        download("msak", 3, 138.886555),
        trace("msak", "upload", 3, 105.586567),
    ]);
    let d = score(&rows, "download", false);
    let u = score(&rows, "upload", false);
    assert_eq!(
        (d.qualification, u.qualification),
        ("provisional", "provisional")
    );
    assert!((d.sustained_mbps.unwrap() - 59.53712).abs() < 0.00001);
    assert!((u.sustained_mbps.unwrap() - 50.48371).abs() < 0.00001);
    assert!(d.contributors[1].median_of.is_some());
    assert!(d.ceiling_mbps.is_none());
    assert!((u.ceiling_mbps.unwrap() - 105.586567).abs() < 0.00001);
    let report = finish(
        Session {
            traces: rows.clone(),
            consent: true,
            ..Default::default()
        },
        &budget(5_000_000_000),
        None,
    );
    let output = super::super::display::render_results(&report, false, false);
    assert!(output.contains("Download: 59.54 Mbps (provisional)"));
    assert!(output.contains("Upload: 50.48 Mbps (provisional)"));
    assert!(output.contains("median of 3.40, 117.39, 138.89"));
    assert!(output.contains("Fastest repeatable: 105.59 Mbps via M-Lab"));
    assert!(output.contains("Cloudflare rate is provisional"));
    rows.push(download("cloudflare", 2, 1.68));
    let result = score(&rows, "download", false);
    assert_eq!(result.qualification, "measured");
    assert!(result.contributors.iter().all(|c| c.weight == 0.5));
    assert_eq!(result.fastest.unwrap().provider, "cloudflare");
}
#[test]
fn separate_route_or_interrupted_recheck_cannot_settle_a_vote() {
    let mut rows = vec![
        download("cloudflare", 1, 10.),
        download("msak", 1, 100.),
        download("msak", 2, 100.),
        download("cloudflare", 2, 10.),
    ];
    rows[3].route = "other".into();
    assert_eq!(score(&rows, "download", false).qualification, "provisional");
    rows[3].route = "cloudflare".into();
    rows[3].raw.stop_reason = "byte-limit".into();
    assert_eq!(score(&rows, "download", false).qualification, "provisional");
    rows[3] = download("cloudflare", 2, 100.);
    let next = confirmations(&rows, false, &[]);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].provider, "cloudflare");
    assert_eq!(next[0].pass, 3);
    rows.push(download("cloudflare", 3, 99.));
    assert_eq!(score(&rows, "download", false).sustained_mbps, Some(99.5));
}
#[test]
fn thresholds_diagnostics_and_late_conflicts() {
    let mut rows = vec![
        download("cloudflare", 1, 80.),
        download("msak", 1, 100.),
        download("ndt7", 1, 2000.),
    ];
    assert_eq!(score(&rows, "download", false).sustained_mbps, Some(90.));
    assert!(!score(&rows, "download", false).variable);
    assert_eq!(confirmations(&rows, false, &[]).len(), 1);
    rows.push(download("msak", 2, 140.));
    let pending = confirmations(&rows, false, &[]);
    assert_eq!(pending[0].provider, "cloudflare");
    assert_eq!(pending[1].pass, 3);
    let stop = vec![download("cloudflare", 1, 0.), download("msak", 1, 20.)];
    assert_eq!(confirmations(&stop, false, &[]).len(), 2);
    assert_eq!(score(&stop, "download", false).sustained_mbps, Some(10.));
    let rate = download("cloudflare", 1, 100.);
    assert!(score(&[rate], "download", false).ceiling_mbps.is_none());
}
#[test]
fn deep_reverses_base_order_and_weights_networks_once() {
    let plan = base(vec!["cloudflare", "librespeed", "cachefly"], true, false);
    assert_eq!(plan.len(), 10);
    for (a, b) in plan.iter().take(5).zip(plan.iter().rev().take(5)) {
        assert_eq!(a.provider, b.provider);
    }
    let mut second = download("cloudflare", 2, 60.);
    second.purpose = "base".into();
    second.raw.points.truncate(13);
    let rows = vec![
        download("cloudflare", 1, 20.),
        second,
        download("cachefly", 1, 100.),
        download("ndt7", 1, 999.),
    ];
    let e = score(&rows, "download", true);
    assert_eq!(e.sustained_mbps, Some(68.));
    assert_eq!(e.qualification, "measured");
    assert_eq!(e.contributors.len(), 2);
    assert_eq!(confirmations(&rows, true, &[]).len(), 2);
}
#[test]
fn incomplete_lanes_invalid_reports_or_bad_window_do_not_score() {
    let mut t = trace("msak", "upload", 1, 20.);
    t.confirmed_lanes = 1;
    assert!(measure(&t).is_err());
    t.confirmed_lanes = 2;
    t.report_age_ms = Some(1801.);
    assert!(measure(&t).is_err());
    t.report_age_ms = None;
    t.raw.accounting = "sender-drained".into();
    assert!(measure(&t).is_err());
    t.raw.accounting = "server-received".into();
    t.raw.points.truncate(13);
    assert_eq!(measure(&t).unwrap().ms, 4000.);
    t.raw.points[8].valid = false;
    assert!(measure(&t).is_err());
    t.raw.points[8].valid = true;
    t.raw.points[9].bytes = 0;
    assert!(measure(&t).is_err());
}
#[test]
fn display_window_weights_elapsed_time_and_excludes_gaps() {
    let mut points = vec![
        CounterPoint {
            t: 0.,
            bytes: 0,
            valid: true,
        },
        CounterPoint {
            t: 1000.,
            bytes: 1_000_000,
            valid: true,
        },
        CounterPoint {
            t: 2500.,
            bytes: 1_000_000,
            valid: true,
        },
    ];
    assert_eq!(preview(&points), Some(2.));
    points[1].valid = false;
    assert_eq!(preview(&points), None);
    points.push(CounterPoint {
        t: 2502.,
        bytes: 3_000_000,
        valid: true,
    });
    assert_eq!(preview(&points), None);
}
#[test]
fn references_need_matched_samples_and_one_vote_per_host() {
    let mut a = ProbeSet::new("https://a.test");
    a.samples.idle = vec![20.; 10];
    a.samples.download = vec![42.; 5];
    a.attempts.idle = 10;
    let mut b = ProbeSet::new("https://b.test");
    b.samples.idle = vec![100.; 5];
    b.samples.download = vec![345.; 4];
    b.failures.upload = 2;
    let latency = latency_v6::score_probes(&[a.clone(), b, a]);
    assert_eq!(latency.ping, Some(60.));
    assert_eq!(latency.jitter, Some(0.));
    assert_eq!(latency.download.ms, Some(42.));
    assert_eq!(latency.download.delta, Some(22.));
    assert_eq!(latency.failures, 2);
    assert_eq!(latency.references.len(), 2);
}
#[tokio::test]
async fn final_http_request_can_be_confirmed_at_the_budget_boundary() {
    let (port, task) = server().await;
    let endpoint = format!("http://127.0.0.1:{port}/cf?secret=private");
    let budget = budget(16384);
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let t = transport::collect(
        Transfer {
            provider: "cloudflare",
            endpoint: &endpoint,
            route: "local",
            direction: "upload",
            duration: Duration::from_secs(2),
            baseline: 0.,
            allowance: 16384,
            pass: 1,
            purpose: "base",
        },
        &client,
        &budget,
        |_, _| {},
    )
    .await;
    task.abort();
    assert_eq!(t.offered_bytes, 16384);
    assert_eq!(t.raw.points.last().unwrap().bytes, 16384);
    assert_eq!(t.confirmed_lanes, 2);
    assert!(!t.raw.endpoint.contains("private"));
    assert_eq!(budget.reason(), "byte-limit");
}
#[test]
fn reserve_the_missing_direction_and_obey_rate_limits() {
    let mut s = Session::default();
    let dl = Job::new("cloudflare", "download", "base", 1, 10000);
    let up = Job::new("cloudflare", "upload", "base", 1, 10000);
    assert_eq!(s.allowance(&dl, &VecDeque::from([up.clone()]), 1001), 750);
    assert_eq!(s.allowance(&up, &VecDeque::from([dl.clone()]), 1001), 500);
    s.refuse("cloudflare", "HTTP 429");
    assert_eq!(s.allowance(&dl, &VecDeque::from([up]), 1001), 1001);
    assert!(!s.allowed("msak"));
    s.consent = true;
    s.refuse("msak", "HTTP 429");
    assert!(!s.allowed("ndt7") && !s.allowed("msak"));
}
#[tokio::test]
async fn tiny_budget_returns_missing_data_without_sending_requests() {
    let r = run(
        SpeedTestConfig {
            max_bytes: Some(1),
            ..Default::default()
        },
        |_, _| {},
        None,
    )
    .await;
    let m = r.measurement.as_ref().unwrap();
    assert_eq!(r.methodology_version, "6.2");
    assert_eq!(m.stop_reason, "byte-limit");
    assert!(m.jobs.is_empty() && m.traces.is_empty() && m.download.sustained_mbps.is_none());
    let output = super::super::display::render_results(&r, false, false);
    assert!(output.contains("Methodology 6.2"));
    assert!(output.contains("Download: Unavailable"));
}

#[test]
fn decimal_budgets_and_stable_live_units_match_the_contract() {
    assert_eq!(format_bytes(profile(false).default_max_bytes), "5.00 GB");
    assert_eq!(format_bytes(profile(true).default_max_bytes), "20.00 GB");
    let job = Job::new("msak", "download", "confirm", 2, 8000);
    let base = job.progress_label("Download", None);
    for v in [0.262, 5., 573., 1001.] {
        let label = job.progress_label("Download", Some(v));
        assert!(label.contains("Recheck 2") && label.ends_with("Mbps"));
        assert_eq!(label.len(), base.len());
    }
}

#[tokio::test]
async fn a_rate_limited_reference_prevents_further_jobs_on_that_host() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}/", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut request = [0; 1024];
        assert!(tcp.read(&mut request).await.unwrap() > 0);
        tcp.write_all(
            b"HTTP/1.1 429 Too Many Requests\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        )
        .await
        .unwrap();
    });
    let mut session = Session::default();
    session.probes.push(ProbeSet::new(&endpoint));
    session.targets.insert(
        "cloudflare".into(),
        ("127.0.0.1".into(), endpoint.clone(), endpoint),
    );
    let client = reqwest::Client::builder().no_proxy().build().unwrap();
    let budget = budget(1_000_000);
    latency_v6::idle(&mut session.probes, 20, &client, &budget, |_| {}).await;
    server.await.unwrap();
    assert!(!session.allowed("cloudflare"));
    session
        .execute(
            Job::new("cloudflare", "upload", "base", 1, 10000),
            &VecDeque::new(),
            &client,
            &budget,
            &|_, _, _, _| {},
        )
        .await;
    assert_eq!(session.jobs[0].reason.as_deref(), Some("HTTP 429"));
    assert_eq!(budget.used(), 0);
    assert!(session.traces.is_empty());
}
