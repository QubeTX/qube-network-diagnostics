use serde::Serialize;

use super::ping;
use super::DiagnosticResult;

#[derive(Debug, Clone, Serialize)]
pub struct LatencyResult {
    pub host: String,
    pub label: String,
    pub reachable: Option<bool>,
    pub min_ms: Option<f64>,
    pub avg_ms: Option<f64>,
    pub max_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub packet_loss: Option<f64>,
    pub packets_requested: u32,
    pub packets_sent: Option<u32>,
    pub packets_received: Option<u32>,
    pub echo_replies_observed: u32,
    pub probe_evidence: ping::PingEvidence,
}

const TARGETS: &[(&str, &str)] = &[
    ("1.1.1.1", "Cloudflare"),
    ("8.8.8.8", "Google DNS"),
    ("208.67.222.222", "OpenDNS"),
];

/// Probes per target. Six samples give the average enough support that one
/// slow reply doesn't flip the verdict; the per-command budget scales with
/// the count via `util::ping_budget` (a 6-probe burst can take ~12-16s on a
/// degraded link, beyond the old fixed 10s cap).
const SAMPLES: u32 = 6;

pub async fn check() -> (DiagnosticResult, Vec<LatencyResult>) {
    // Ping all targets concurrently. `join_all` preserves input order, so the
    // reachable/avg computations below are identical to the sequential version.
    let results: Vec<LatencyResult> = futures_util::future::join_all(
        TARGETS
            .iter()
            .map(|(host, label)| ping_multiple(host, label, SAMPLES)),
    )
    .await;

    let result = latency_verdict(&results);

    (result, results)
}

/// Pure verdict over the per-target results — unit-testable without a network.
///
/// - 0 reachable → Fail
/// - exactly 1 reachable → Warn (partial reachability) regardless of that
///   target's latency — a single target's path latency must not set the
///   message when the other two are dark
/// - ≥2 reachable → average-based thresholds (>200ms high, >100ms moderate),
///   plus the partial-reachability Warn when one target is still missing
fn latency_verdict(results: &[LatencyResult]) -> DiagnosticResult {
    let reachable = results.iter().filter(|r| r.reachable == Some(true)).count();
    let total = results.len();
    let unavailable = results
        .iter()
        .filter(|r| r.probe_evidence != ping::PingEvidence::Complete)
        .count();
    // Each responding endpoint contributes one average, as in the verdict
    // thresholds. Missing measurements never contribute a zero.
    let mut measured = 0;
    let mut total_ms = 0.0;
    for avg in results.iter().filter_map(|target| target.avg_ms) {
        measured += 1;
        total_ms += avg;
    }
    let average = (measured > 0).then(|| total_ms / f64::from(measured));
    let ping = match average {
        Some(ms) if ms < 1.0 => "Ping <1 ms avg".to_owned(),
        Some(ms) => format!("Ping {ms:.0} ms avg"),
        None => "Ping unavailable".to_owned(),
    };
    let coverage = format!("{reachable}/{total} hosts replied");
    if unavailable > 0 || total == 0 {
        return DiagnosticResult::skip(
            "Latency",
            format!("{ping}; incomplete ({reachable}/{total})"),
        );
    }
    if reachable == 0 {
        return DiagnosticResult::fail("Latency", "No ping replies from any target");
    }

    let summary = format!("{ping} ({coverage})");
    match average {
        None => DiagnosticResult::skip("Latency", format!("{ping} ({coverage})")),
        Some(_) if reachable == 1 => DiagnosticResult::warn("Latency", summary),
        Some(ms) if ms > 200.0 => DiagnosticResult::warn(
            "Latency",
            format!("{ping} - high ({reachable}/{total} hosts)"),
        ),
        Some(ms) if ms > 100.0 => DiagnosticResult::warn(
            "Latency",
            format!("{ping} - moderate ({reachable}/{total} hosts)"),
        ),
        Some(_) if reachable < total => DiagnosticResult::warn("Latency", summary),
        Some(_) => DiagnosticResult::ok("Latency", summary),
    }
}

async fn ping_multiple(host: &str, label: &str, count: u32) -> LatencyResult {
    result_from_stats(host, label, &ping::run_ping(host, count).await)
}

fn result_from_stats(host: &str, label: &str, stats: &ping::PingStats) -> LatencyResult {
    LatencyResult {
        host: host.to_string(),
        label: label.to_string(),
        reachable: stats.reachable(),
        min_ms: stats.min_ms(),
        avg_ms: stats.avg_ms(),
        max_ms: stats.max_ms(),
        jitter_ms: stats.jitter_ms(),
        packet_loss: stats.packet_loss_pct,
        packets_requested: stats.requested,
        packets_sent: stats.sent,
        packets_received: stats.replies,
        echo_replies_observed: stats.received(),
        probe_evidence: stats.evidence,
    }
}

#[cfg(test)]
mod tests {
    use super::super::DiagnosticStatus;
    use super::*;

    fn target(label: &str, reachable: bool, avg_ms: Option<f64>) -> LatencyResult {
        LatencyResult {
            host: "192.0.2.1".to_string(),
            label: label.to_string(),
            reachable: Some(reachable),
            min_ms: avg_ms,
            avg_ms,
            max_ms: avg_ms,
            jitter_ms: None,
            packet_loss: Some(if reachable { 0.0 } else { 100.0 }),
            packets_requested: 6,
            packets_sent: Some(6),
            packets_received: Some(if reachable { 6 } else { 0 }),
            echo_replies_observed: if reachable { 6 } else { 0 },
            probe_evidence: ping::PingEvidence::Complete,
        }
    }

    #[test]
    fn all_reachable_low_ok() {
        let results = [
            target("Cloudflare", true, Some(10.0)),
            target("Google DNS", true, Some(12.0)),
            target("OpenDNS", true, Some(15.0)),
        ];
        let result = latency_verdict(&results);
        assert_eq!(result.status, DiagnosticStatus::Ok);
        assert_eq!(result.summary, "Ping 12 ms avg (3/3 hosts replied)");
    }

    #[test]
    fn all_reachable_moderate_warns() {
        let results = [
            target("Cloudflare", true, Some(120.0)),
            target("Google DNS", true, Some(130.0)),
            target("OpenDNS", true, Some(140.0)),
        ];
        let v = latency_verdict(&results);
        assert_eq!(v.status, DiagnosticStatus::Warn);
        assert!(v.summary.contains("moderate"));
    }

    #[test]
    fn all_reachable_high_warns() {
        let results = [
            target("Cloudflare", true, Some(250.0)),
            target("Google DNS", true, Some(260.0)),
            target("OpenDNS", true, Some(270.0)),
        ];
        let v = latency_verdict(&results);
        assert_eq!(v.status, DiagnosticStatus::Warn);
        assert!(v.summary.contains("high"));
    }

    /// The dominance regression test: with exactly one reachable target, its
    /// latency must not produce a "High latency" verdict — the partial
    /// reachability is the story.
    #[test]
    fn one_reachable_high_latency_reports_partial_not_high() {
        let results = [
            target("Cloudflare", true, Some(250.0)),
            target("Google DNS", false, None),
            target("OpenDNS", false, None),
        ];
        let v = latency_verdict(&results);
        assert_eq!(v.status, DiagnosticStatus::Warn);
        assert!(
            v.summary.contains("250 ms avg (1/3 hosts replied)"),
            "summary should report partial reachability, got: {}",
            v.summary
        );
        assert!(!v.summary.contains("high"));
    }

    #[test]
    fn two_of_three_low_avg_warns_partial() {
        let results = [
            target("Cloudflare", true, Some(10.0)),
            target("Google DNS", true, Some(12.0)),
            target("OpenDNS", false, None),
        ];
        let v = latency_verdict(&results);
        assert_eq!(v.status, DiagnosticStatus::Warn);
        assert_eq!(v.summary, "Ping 11 ms avg (2/3 hosts replied)");
    }

    #[test]
    fn none_reachable_fails() {
        let results = [
            target("Cloudflare", false, None),
            target("Google DNS", false, None),
            target("OpenDNS", false, None),
        ];
        assert_eq!(latency_verdict(&results).status, DiagnosticStatus::Fail);
    }

    #[test]
    fn unavailable_probe_is_not_failed_reachability_or_fabricated_loss() {
        for evidence in [
            ping::PingEvidence::ToolUnavailable,
            ping::PingEvidence::TimedOut,
            ping::PingEvidence::Unparseable,
            ping::PingEvidence::Incomplete,
        ] {
            let result = result_from_stats(
                "192.0.2.1",
                "test",
                &ping::PingStats::unavailable(6, evidence),
            );
            assert_eq!(result.packet_loss, None);
            assert_eq!(result.reachable, None);
            assert_eq!(result.packets_sent, None);
            assert_eq!(latency_verdict(&[result]).status, DiagnosticStatus::Skip);
        }
    }

    #[test]
    fn incomplete_probes_preserve_observed_ping_without_inventing_rtt() {
        let missing = result_from_stats(
            "192.0.2.2",
            "missing",
            &ping::PingStats::unavailable(6, ping::PingEvidence::TimedOut),
        );
        let unavailable = latency_verdict(std::slice::from_ref(&missing));
        assert!(!unavailable.summary.contains("ms"));
        let partial = latency_verdict(&[target("test", true, Some(0.4)), missing]);
        assert_eq!(partial.status, DiagnosticStatus::Skip);
        assert_eq!(partial.summary, "Ping <1 ms avg; incomplete (1/2)");
    }

    #[test]
    fn actual_no_reply_measurement_retains_counts_and_loss() {
        let stats = ping::parse_ping("6 packets transmitted, 0 received, 100% packet loss", 6);
        let result = result_from_stats("192.0.2.1", "test", &stats);
        assert_eq!(result.packets_sent, Some(6));
        assert_eq!(result.packets_received, Some(0));
        assert_eq!(result.packet_loss, Some(100.0));
    }
}
