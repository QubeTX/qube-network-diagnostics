//! Receiver-accounted measurements. Keep the v5 estimator separate for historical replay.
use super::measurement_v5::{MeasurementTrace, ObservedRange};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::LazyLock,
};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub cap_ms: u64,
    pub direction_ms: u64,
    pub idle_count: usize,
    pub default_max_bytes: u64,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Contract {
    pub version: String,
    pub profiles: BTreeMap<String, Profile>,
    pub warmup_ms: f64,
    pub minimum_ms: f64,
    pub sample_ms: u64,
    pub confirmation_ms: u64,
    pub tolerance: f64,
    pub variation_threshold: f64,
    pub minimum_ping_samples: usize,
    pub minimum_jitter_samples: usize,
    pub parallel_upload_threshold_ms: f64,
    pub clouvider_upload_max_bytes: u64,
    pub max_request_bytes: u64,
    pub max_report_age_ms: f64,
    pub network_groups: BTreeMap<String, String>,
}
pub static CONTRACT: LazyLock<Contract> = LazyLock::new(|| {
    serde_json::from_str(include_str!("measurement-contract-v6.json"))
        .expect("embedded SpeedQX contract")
});
pub fn profile(deep: bool) -> &'static Profile {
    &CONTRACT.profiles[if deep { "full" } else { "fast" }]
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Trace {
    #[serde(flatten)]
    pub raw: MeasurementTrace,
    pub pass: u8,
    pub purpose: String,
    pub route: String,
    pub confirmed_lanes: u32,
    pub offered_bytes: u64,
    pub max_gap_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_age_ms: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contributor {
    pub network: String,
    pub provider: String,
    pub weight: f64,
    pub mbps: f64,
    pub passes: Vec<f64>,
    pub variation: Option<ObservedRange>,
    pub inconsistent: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verified: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub median_of: Option<[f64; 3]>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Fastest {
    pub network: String,
    pub provider: String,
    pub route: String,
    pub runs: Vec<f64>,
    pub mbps: f64,
}
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub sustained_mbps: Option<f64>,
    pub variable: bool,
    pub ceiling_mbps: Option<f64>,
    pub fastest: Option<Fastest>,
    pub contributors: Vec<Contributor>,
    pub tied: Vec<String>,
    pub qualification: &'static str,
    pub measured_ms: f64,
    pub measured_bytes: u64,
    pub samples: usize,
    pub repeatability: Option<ObservedRange>,
    pub warnings: Vec<String>,
}
#[derive(Default, Debug, Clone, Copy)]
pub struct Total {
    pub bytes: u64,
    pub ms: f64,
    pub samples: usize,
}
impl Total {
    pub fn rate(self) -> f64 {
        self.bytes as f64 * 0.008 / self.ms
    }
    fn add(&mut self, other: Total) {
        self.bytes += other.bytes;
        self.ms += other.ms;
        self.samples += other.samples;
    }
}

pub fn measure(t: &Trace) -> Result<Total, &str> {
    let raw = &t.raw;
    if let Some(message) = &raw.integrity_error {
        return Err(message);
    }
    if raw.stop_reason == "failed" {
        return Err(t.reason.as_deref().unwrap_or("Transfer failed"));
    }
    let expected = match (raw.direction.as_str(), raw.transport.as_str()) {
        ("download", _) => "received",
        ("upload", "websocket") => "server-received",
        _ => "completed-request",
    };
    if raw.streams == 0 || t.confirmed_lanes != raw.streams || raw.accounting != expected {
        return Err("Incomplete receiver evidence");
    }
    if t.report_age_ms
        .is_some_and(|age| age > CONTRACT.max_report_age_ms)
    {
        return Err("Receiver reports expired");
    }
    if !raw.warmup_ms.is_finite() || raw.warmup_ms < 0.0 {
        return Err("Invalid warm-up");
    }
    let points = &raw.points;
    if points
        .iter()
        .any(|p| !p.t.is_finite() || p.t < 0.0 || p.bytes > 9_007_199_254_740_991)
    {
        return Err("Invalid counters");
    }
    let mut total = Total::default();
    for pair in points.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        if b.t <= a.t || b.bytes < a.bytes {
            return Err("Invalid counters");
        }
        if a.t < points[0].t + raw.warmup_ms || !a.valid || !b.valid {
            continue;
        }
        total.bytes += b.bytes - a.bytes;
        total.ms += b.t - a.t;
        total.samples += 1;
    }
    if total.ms < CONTRACT.minimum_ms || total.samples < 2 {
        Err("Insufficient time after warm-up")
    } else {
        Ok(total)
    }
}

fn spread(values: &[f64]) -> Option<ObservedRange> {
    (values.len() > 1).then(|| ObservedRange {
        lower: values.iter().copied().fold(f64::INFINITY, f64::min),
        upper: values.iter().copied().fold(0., f64::max),
    })
}
fn varied(values: &[f64]) -> bool {
    spread(values).is_some_and(|r| r.lower < (1. - CONTRACT.variation_threshold) * r.upper)
}
pub fn agree(a: f64, b: f64) -> bool {
    (a - b).abs() <= CONTRACT.tolerance * a.max(b)
}
fn confirm(runs: &[f64]) -> Option<f64> {
    match *runs {
        [a, b] if a.min(b) > 0. && agree(a, b) => Some(a.min(b)),
        [a, b, c] => {
            let mut sorted = [a, b, c];
            sorted.sort_by(f64::total_cmp);
            let [lo, mid, hi] = sorted;
            (mid > 0. && (agree(lo, mid) || agree(mid, hi))).then_some(mid)
        }
        _ => None,
    }
}
#[derive(Clone, Copy)]
struct Pass<'a> {
    trace: &'a Trace,
    rate: f64,
}
type Passes<'a> = BTreeMap<u8, Pass<'a>>;
fn verifies(passes: &Passes) -> bool {
    let mut completed = passes
        .values()
        .filter(|p| p.trace.raw.stop_reason == "complete");
    completed
        .clone()
        .find(|p| p.trace.purpose == "base")
        .is_some_and(|b| {
            completed.any(|p| p.trace.purpose == "confirm" && !varied(&[b.rate, p.rate]))
        })
}
fn correction(passes: &Passes) -> Option<[f64; 3]> {
    if passes.len() != 3
        || passes
            .values()
            .any(|p| p.trace.raw.stop_reason != "complete")
    {
        return None;
    }
    let (a, b, c) = (passes.get(&1)?, passes.get(&2)?, passes.get(&3)?);
    if a.trace.purpose != "base" || b.trace.purpose != "confirm" || c.trace.purpose != "confirm" {
        return None;
    }
    (!varied(&[b.rate, c.rate]) && varied(&[a.rate, b.rate]) && varied(&[a.rate, c.rate]))
        .then_some([a.rate, b.rate, c.rate])
}
#[derive(Default)]
struct Network<'a> {
    provider: &'a str,
    routes: BTreeMap<&'a str, Passes<'a>>,
    base: Vec<f64>,
    total: Total,
}
pub fn score(traces: &[Trace], direction: &str, deep: bool) -> Estimate {
    let mut groups: BTreeMap<&str, Network> = BTreeMap::new();
    let mut warnings = BTreeSet::new();
    for t in traces {
        let r = &t.raw;
        let Some(network) = CONTRACT.network_groups.get(&r.provider) else {
            warnings.insert("Unknown network".into());
            continue;
        };
        if r.direction != direction || t.purpose == "diagnostic" || r.provider == "ndt7" {
            continue;
        }
        let m = match measure(t) {
            Ok(m) => m,
            Err(e) => {
                warnings.insert(format!("{}: {e}", r.provider));
                continue;
            }
        };
        if t.max_gap_ms > 2. * CONTRACT.sample_ms as f64 {
            warnings.insert(format!("Delayed sampling on {}", r.provider));
        }
        let g = groups.entry(network).or_default();
        if g.routes.values().any(|p| p.contains_key(&t.pass)) {
            continue;
        }
        g.provider = &r.provider;
        g.routes.entry(&t.route).or_default().insert(
            t.pass,
            Pass {
                trace: t,
                rate: m.rate(),
            },
        );
        if t.purpose == "base" {
            g.total.add(m);
            g.base.push(m.rate());
        }
    }
    groups.retain(|_, g| g.total.ms > 0.);
    let count = groups.len();
    let mut total = Total::default();
    let mut candidates = Vec::new();
    let mut contributors = Vec::new();
    let mut observations = Vec::new();
    for (network, g) in groups {
        total.add(g.total);
        let mut inconsistent = false;
        let mut verified = false;
        for (route, passes) in &g.routes {
            let runs: Vec<_> = passes.values().map(|p| p.rate).collect();
            inconsistent |= varied(&runs);
            if !deep {
                observations.extend_from_slice(&runs);
                verified |= verifies(passes)
            }
            if let Some(mbps) = confirm(&runs) {
                candidates.push(Fastest {
                    network: network.into(),
                    provider: g.provider.into(),
                    route: (*route).into(),
                    runs,
                    mbps,
                });
            }
        }
        if inconsistent {
            warnings.insert(format!("{network} passes differed by over 20%"));
        }
        let median_of = if !deep && g.routes.len() == 1 {
            g.routes.values().next().and_then(correction)
        } else {
            None
        };
        let mbps = median_of
            .map(|mut rates| {
                rates.sort_by(f64::total_cmp);
                rates[1]
            })
            .unwrap_or_else(|| g.total.rate());
        contributors.push(Contributor {
            network: network.into(),
            provider: g.provider.into(),
            weight: 1. / count as f64,
            mbps,
            variation: spread(&g.base),
            passes: g.base,
            inconsistent,
            verified: (!deep).then_some(verified || median_of.is_some()),
            median_of,
        });
    }
    let rates: Vec<_> = contributors.iter().map(|c| c.mbps).collect();
    let inconsistent = contributors.iter().any(|c| c.inconsistent);
    let variable = varied(&rates) || varied(&observations) || inconsistent;
    let mut qualification = if count == 0 {
        "unavailable"
    } else {
        "measured"
    };
    if variable {
        for c in contributors.iter().filter(|c| c.verified == Some(false)) {
            qualification = "provisional";
            warnings.insert(format!(
                "{} rate is provisional. No complete same-route recheck verified it within 20%.",
                c.network
            ));
        }
    }
    candidates.sort_by(|a, b| b.mbps.total_cmp(&a.mbps).then(a.route.cmp(&b.route)));
    let ceiling_mbps = candidates.first().map(|c| c.mbps);
    let tied = candidates
        .iter()
        .filter(|c| Some(c.mbps) == ceiling_mbps)
        .map(|c| c.provider.clone())
        .collect();
    let sustained_mbps = (count > 0).then(|| rates.iter().sum::<f64>() / count as f64);
    if count == 0 {
        warnings.insert("No qualifying transfer".into());
    }
    if count == 1 {
        warnings.insert("One network measured".into());
    }
    if varied(&rates) {
        warnings.insert("Network speeds differed by over 20%".into());
    } else if variable && !inconsistent {
        warnings.insert("Individual pass speeds differed by over 20%".into());
    }
    if ceiling_mbps.zip(sustained_mbps).is_some_and(|(c, s)| c < s) {
        warnings.insert("Only a lower rate repeated consistently".into());
    }
    Estimate {
        sustained_mbps,
        variable,
        ceiling_mbps,
        fastest: candidates.into_iter().next(),
        contributors,
        tied,
        qualification,
        measured_ms: total.ms,
        measured_bytes: total.bytes,
        samples: total.samples,
        repeatability: spread(&rates),
        warnings: warnings.into_iter().collect(),
    }
}

/// Display only. Integrate up to two seconds without crossing invalid intervals.
pub fn preview(points: &[super::measurement_v5::CounterPoint]) -> Option<f64> {
    let (mut ms, mut bytes) = (0.0, 0.0);
    for pair in points.windows(2).rev() {
        let (a, b) = (&pair[0], &pair[1]);
        let dt = b.t - a.t;
        if ms >= 2000. || !a.valid || !b.valid || dt <= 0. || b.bytes < a.bytes {
            break;
        }
        let overlap = dt.min(2000. - ms);
        bytes += (b.bytes - a.bytes) as f64 * (overlap / dt);
        ms += overlap;
    }
    (ms >= CONTRACT.sample_ms as f64 / 2.).then(|| bytes * 0.008 / ms)
}
