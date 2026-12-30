//! Match loaded and idle probes by reference. Never pool raw latencies across hosts.
use super::{acquisition_v5::RunBudget, measurement_v6::CONTRACT, LatencyStats};
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use tokio::time::sleep;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Phases<T> {
    pub idle: T,
    pub download: T,
    pub upload: T,
}
impl<T> Phases<T> {
    fn get(&self, phase: &str) -> &T {
        match phase {
            "download" => &self.download,
            "upload" => &self.upload,
            _ => &self.idle,
        }
    }
    fn get_mut(&mut self, phase: &str) -> &mut T {
        match phase {
            "download" => &mut self.download,
            "upload" => &mut self.upload,
            _ => &mut self.idle,
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProbeSet {
    pub reference: String,
    pub samples: Phases<Vec<f64>>,
    pub attempts: Phases<usize>,
    pub failures: Phases<usize>,
    #[serde(skip)]
    pub(crate) url: String,
    #[serde(skip)]
    pub(crate) limited: bool,
}
impl ProbeSet {
    pub(crate) fn new(url: &str) -> Self {
        let reference = url::Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .unwrap_or_default();
        Self {
            reference,
            url: url.into(),
            ..Self::default()
        }
    }
    async fn sample(&mut self, client: &Client, phase: &str, warmup: bool) {
        let start = Instant::now();
        let answer = async {
            let mut response = client
                .get(&self.url)
                .query(&[("sqx", rand::random::<u64>())])
                .header("Cache-Control", "no-store")
                .timeout(Duration::from_millis(1500))
                .send()
                .await
                .ok()?;
            self.limited = response.status().as_u16() == 429;
            if !response.status().is_success() || response.content_length().unwrap_or(0) > 1024 {
                return None;
            }
            let mut size = 0;
            while let Some(chunk) = response.chunk().await.ok()? {
                size += chunk.len();
                if size > 1024 {
                    return None;
                }
            }
            Some(start.elapsed().as_secs_f64() * 1000.)
        }
        .await;
        if !warmup {
            *self.attempts.get_mut(phase) += 1;
            if let Some(ms) = answer {
                self.samples.get_mut(phase).push(ms)
            } else {
                *self.failures.get_mut(phase) += 1;
            }
        }
    }
    pub(crate) fn baseline(&self) -> f64 {
        LatencyStats::from_rtts(&self.samples.idle).map_or(0., |s| s.p50)
    }
}
pub(crate) async fn idle(
    refs: &mut [ProbeSet],
    n: usize,
    client: &Client,
    budget: &RunBudget,
    progress: impl Fn(f64) + Sync,
) {
    let work = futures_util::future::join_all(refs.iter_mut().enumerate().map(|(i, r)| {
        let update = &progress;
        async move {
            sleep(Duration::from_millis(i as u64 * 40)).await;
            r.sample(client, "idle", true).await;
            while !r.limited && r.samples.idle.len() < n && r.attempts.idle < n + 3 {
                r.sample(client, "idle", false).await;
                if i == 0 {
                    update(r.samples.idle.len() as f64 / n as f64);
                }
                if r.failures.idle >= 3 && r.samples.idle.is_empty() {
                    break;
                }
                if r.samples.idle.len() < n {
                    sleep(Duration::from_millis(65)).await;
                }
            }
        }
    }));
    tokio::select! {_=work=>{},_=budget.wait_stopped()=>{},_=sleep(Duration::from_millis(if n==20{7500}else{15000}))=>{}}
}
pub(crate) async fn loaded(refs: &mut [ProbeSet], client: &Client, phase: &str) {
    futures_util::future::join_all(
        refs.iter_mut()
            .filter(|r| r.samples.idle.len() >= CONTRACT.minimum_ping_samples)
            .enumerate()
            .map(|(i, r)| async move {
                sleep(Duration::from_millis(
                    CONTRACT.warmup_ms as u64 + 250 * i as u64,
                ))
                .await;
                while !r.limited {
                    r.sample(client, phase, false).await;
                    sleep(Duration::from_millis(500)).await;
                }
            }),
    )
    .await;
    std::future::pending::<()>().await;
}
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub count: usize,
    pub median: Option<f64>,
    pub jitter: Option<f64>,
    pub attempted: usize,
    pub failed: usize,
}
#[derive(Debug, Clone, Serialize)]
pub struct Reference {
    pub reference: String,
    #[serde(flatten)]
    pub phases: Phases<Row>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Loaded {
    pub ms: Option<f64>,
    pub delta: Option<f64>,
    pub references: Vec<String>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Latency {
    pub references: Vec<Reference>,
    pub ping: Option<f64>,
    pub jitter: Option<f64>,
    pub download: Loaded,
    pub upload: Loaded,
    pub failures: usize,
    pub attempts: usize,
}
fn mean(values: impl Iterator<Item = f64>) -> Option<f64> {
    let (total, n) = values.fold((0., 0), |(sum, n), v| (sum + v, n + 1));
    (n > 0).then(|| total / n as f64)
}
pub fn score_probes(sets: &[ProbeSet]) -> Latency {
    // Preserve the reference order of the trace for report replay.
    let mut hosts: Vec<ProbeSet> = Vec::new();
    let mut failures = 0;
    let mut attempts = 0;
    for s in sets {
        let index = hosts
            .iter()
            .position(|r| r.reference == s.reference)
            .unwrap_or_else(|| {
                hosts.push(ProbeSet {
                    reference: s.reference.clone(),
                    ..Default::default()
                });
                hosts.len() - 1
            });
        let r = &mut hosts[index];
        for phase in ["idle", "download", "upload"] {
            r.samples.get_mut(phase).extend(
                s.samples
                    .get(phase)
                    .iter()
                    .copied()
                    .filter(|v| v.is_finite() && *v >= 0.),
            );
            *r.attempts.get_mut(phase) += *s.attempts.get(phase);
            attempts += *s.attempts.get(phase);
            *r.failures.get_mut(phase) += *s.failures.get(phase);
            failures += *s.failures.get(phase);
        }
    }
    let mut references = Vec::new();
    for r in hosts {
        let row = |phase: &str| {
            let v = r.samples.get(phase);
            let stats =
                LatencyStats::from_rtts(v).filter(|_| v.len() >= CONTRACT.minimum_ping_samples);
            Row {
                count: v.len(),
                median: stats.as_ref().map(|s| s.p50),
                jitter: stats
                    .filter(|_| v.len() >= CONTRACT.minimum_jitter_samples)
                    .map(|s| s.p95 - s.p50),
                attempted: *r.attempts.get(phase),
                failed: *r.failures.get(phase),
            }
        };
        references.push(Reference {
            phases: Phases {
                idle: row("idle"),
                download: row("download"),
                upload: row("upload"),
            },
            reference: r.reference,
        });
    }
    let loaded = |down: bool| {
        let matched: Vec<_> = references
            .iter()
            .filter_map(|r| {
                let value = if down {
                    &r.phases.download
                } else {
                    &r.phases.upload
                };
                Some((&r.reference, value.median?, r.phases.idle.median?))
            })
            .collect();
        Loaded {
            ms: mean(matched.iter().map(|p| p.1)),
            delta: mean(matched.iter().map(|p| p.1 - p.2)),
            references: matched.iter().map(|p| p.0.clone()).collect(),
        }
    };
    Latency {
        ping: mean(references.iter().filter_map(|r| r.phases.idle.median)),
        jitter: mean(references.iter().filter_map(|r| r.phases.idle.jitter)),
        download: loaded(true),
        upload: loaded(false),
        references,
        failures,
        attempts,
    }
}
