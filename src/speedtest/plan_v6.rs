//! The scheduler is pure so it can be replayed with recorded receiver traces.
use super::measurement_v6::{agree, measure, profile, score, Trace, CONTRACT};
use serde::Serialize;

pub const DIRS: [&str; 2] = ["download", "upload"];
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Job {
    pub provider: String,
    pub direction: String,
    pub purpose: &'static str,
    pub pass: u8,
    pub duration_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_ms: Option<f64>,
}
impl Job {
    /// Keep the rate column fixed in Mbps, including through unit boundaries.
    pub fn progress_label(&self, label: &str, live: Option<f64>) -> String {
        let role = match self.purpose {
            "confirm" => "Recheck",
            "diagnostic" => "Single stream",
            _ => "Base",
        };
        let rate = live
            .map(|v| format!("{v:>9.2} Mbps"))
            .unwrap_or_else(|| "              ".into());
        format!("{label} · {role} {}  {rate}", self.pass)
    }

    pub fn new(
        key: &str,
        direction: &str,
        purpose: &'static str,
        pass: u8,
        duration_ms: u64,
    ) -> Self {
        Self {
            provider: key.into(),
            direction: direction.into(),
            purpose,
            pass,
            duration_ms,
            trace_index: None,
            reason: None,
            started_ms: None,
            ended_ms: None,
        }
    }
}
pub fn transient(reason: Option<&str>) -> bool {
    matches!(
        reason,
        Some("Transfer failed" | "HTTP 500" | "HTTP 502" | "HTTP 503" | "HTTP 504")
    )
}
pub fn base(mut sources: Vec<&str>, deep: bool, reverse: bool) -> Vec<Job> {
    if reverse {
        sources.reverse();
    }
    if let Some(index) = sources
        .iter()
        .position(|key| matches!(*key, "cloudflare" | "librespeed" | "msak"))
    {
        let first = sources.remove(index);
        sources.insert(0, first);
    }
    let mut jobs = vec![];
    for pass in 1..=if deep { 2 } else { 1 } {
        for &key in &sources {
            for d in DIRS {
                if d == "download" || matches!(key, "cloudflare" | "librespeed" | "msak") {
                    jobs.push(Job::new(key, d, "base", pass, profile(deep).direction_ms));
                }
            }
        }
        sources.reverse();
    }
    jobs
}
pub fn confirmations(traces: &[Trace], deep: bool, attempted: &[Job]) -> Vec<Job> {
    let mut pending = vec![];
    for d in DIRS {
        let mut estimate = score(traces, d, deep);
        let disputed = !deep && estimate.variable;
        estimate.contributors.sort_by(|a, b| {
            if disputed {
                a.mbps.total_cmp(&b.mbps)
            } else {
                b.mbps.total_cmp(&a.mbps)
            }
        });
        for (i, c) in estimate.contributors.iter().enumerate() {
            let key = &c.provider;
            let mut add = |pass, priority| {
                pending.push((
                    priority,
                    Job::new(
                        key,
                        d,
                        "confirm",
                        pass,
                        if deep {
                            profile(true).direction_ms
                        } else {
                            CONTRACT.confirmation_ms
                        },
                    ),
                ));
            };
            if deep {
                if c.mbps > 0. && (c.passes.len() == 1 || !agree(c.passes[0], c.passes[1])) {
                    add(3, 0)
                }
                continue;
            }
            if !disputed && (i > 0 || c.mbps <= 0.) {
                continue;
            }
            let same = |t: &&Trace| t.raw.direction == d && t.raw.provider == *key;
            let tried = |pass| {
                traces.iter().filter(same).any(|t| t.pass == pass)
                    || attempted
                        .iter()
                        .any(|j| j.direction == d && j.provider == *key && j.pass == pass)
            };
            if tried(3) {
                continue;
            }
            let Some(first) = traces
                .iter()
                .filter(same)
                .find(|t| t.purpose == "base" && measure(t).is_ok())
            else {
                continue;
            };
            if !tried(2) || first.pass == 2 {
                add(first.pass + 1, if disputed { 0 } else { 2 });
                continue;
            }
            let Some(check) = traces
                .iter()
                .filter(same)
                .find(|t| t.pass == 2 && t.purpose == "confirm")
            else {
                continue;
            };
            if check.raw.stop_reason != "complete" && !transient(check.reason.as_deref()) {
                continue;
            }
            if check.route == first.route && measure(check).is_ok_and(|m| agree(c.mbps, m.rate())) {
                continue;
            }
            add(
                3,
                if disputed && c.verified == Some(false) {
                    1
                } else {
                    3
                },
            );
        }
    }
    pending.sort_by_key(|(priority, _)| *priority);
    pending.into_iter().map(|(_, job)| job).collect()
}
