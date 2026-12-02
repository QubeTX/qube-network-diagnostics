use serde::Serialize;

use super::ping::{self, PingStats};
use super::DiagnosticResult;

#[derive(Debug, Clone, Serialize)]
pub struct GatewayInfo {
    pub ip: String,
    pub reachable: Option<bool>,
    pub latency_ms: Option<f64>,
    pub interface: Option<String>,
    pub packets_requested: u32,
    /// Counts reported by the ping summary, if it could be read.
    pub packets_sent: Option<u32>,
    pub packets_received: Option<u32>,
    pub echo_replies_observed: u32,
    pub probe_evidence: ping::PingEvidence,
}

/// First burst size. If the whole first burst is lost, a second burst of the
/// same size runs after a short pause (covers ARP warm-up and Wi-Fi
/// power-save wakeup), so Fail requires 0/6 replies — a single dropped packet
/// can no longer flip the verdict.
const BURST: u32 = 3;
const SECOND_BURST_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

pub async fn check() -> (DiagnosticResult, Option<GatewayInfo>) {
    check_at(get_default_gateway().await).await
}

/// Probe the gateway from the runner's network snapshot.
pub async fn check_at(gateway: Option<String>) -> (DiagnosticResult, Option<GatewayInfo>) {
    let gateway_ip = match gateway {
        Some(ip) => ip,
        None => {
            return (
                DiagnosticResult::fail("Gateway", "No default gateway detected"),
                None,
            );
        }
    };

    let stats = ping_gateway(&gateway_ip).await;

    let info = GatewayInfo {
        ip: gateway_ip.clone(),
        reachable: stats.reachable(),
        latency_ms: stats.avg_ms(),
        interface: None,
        packets_requested: stats.requested,
        packets_sent: stats.sent,
        packets_received: stats.replies,
        echo_replies_observed: stats.received(),
        probe_evidence: stats.evidence,
    };

    let result = gateway_verdict(&gateway_ip, &stats);

    (result, Some(info))
}

/// Pure verdict over a ping burst — unit-testable without a network.
///
/// - every probe replied → Ok
/// - some probes replied → Warn with the loss percentage
/// - zero replies (across both bursts) → Fail
fn gateway_verdict(ip: &str, stats: &PingStats) -> DiagnosticResult {
    if stats.evidence != ping::PingEvidence::Complete {
        return DiagnosticResult::skip("Gateway", stats.evidence.description());
    }
    let received = stats.received();
    if received == 0 {
        return DiagnosticResult::fail("Gateway", format!("Gateway {} unreachable", ip));
    }

    let lat_str = stats
        .avg_ms()
        .map(|l| format!("{:.0}ms", l))
        .unwrap_or_else(|| "N/A".to_string());

    if Some(received) == stats.sent {
        DiagnosticResult::ok("Gateway", format!("Reachable ({})", lat_str))
    } else {
        let loss = stats.packet_loss_pct.unwrap_or_default();
        DiagnosticResult::warn(
            "Gateway",
            format!("Reachable with {:.0}% packet loss ({} avg)", loss, lat_str),
        )
    }
}

/// Burst of [`BURST`] pings; if every probe is lost, pause briefly and try a
/// second burst, merging the stats (so `sent` reflects both bursts).
async fn ping_gateway(host: &str) -> PingStats {
    let first = ping::run_ping(host, BURST).await;

    if first.received() > 0 || first.evidence != ping::PingEvidence::Complete {
        return first;
    }

    tokio::time::sleep(SECOND_BURST_DELAY).await;

    let second = ping::run_ping(host, BURST).await;

    first.merged_with(second)
}

async fn get_default_gateway() -> Option<String> {
    // `default_net::get_default_gateway` is a synchronous, potentially-blocking
    // syscall; run it off the async runtime so it can't stall the executor.
    // A JoinError (panic in the blocking task) falls back to None, identical
    // to the pre-existing Err path.
    tokio::task::spawn_blocking(|| {
        default_net::get_default_gateway()
            .ok()
            .map(|gw| gw.ip_addr.to_string())
    })
    .await
    .unwrap_or(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stats(sent: u32, times: &[f64]) -> PingStats {
        PingStats {
            requested: sent,
            sent: Some(sent),
            replies: Some(times.len() as u32),
            evidence: ping::PingEvidence::Complete,
            times_ms: times.to_vec(),
            packet_loss_pct: Some(if sent == 0 {
                0.0
            } else {
                (sent as usize - times.len()) as f64 / sent as f64 * 100.0
            }),
        }
    }

    #[test]
    fn all_replies_ok() {
        let result = gateway_verdict("192.168.1.1", &stats(3, &[1.0, 1.2, 0.9]));
        assert_eq!(result.status, super::super::DiagnosticStatus::Ok);
    }

    #[test]
    fn partial_loss_warns_with_pct() {
        let result = gateway_verdict("192.168.1.1", &stats(6, &[1.0, 1.2]));
        assert_eq!(result.status, super::super::DiagnosticStatus::Warn);
        assert!(
            result.summary.contains("loss"),
            "summary: {}",
            result.summary
        );
        assert!(
            result.summary.contains("67%"),
            "summary: {}",
            result.summary
        );
    }

    #[test]
    fn zero_replies_fails() {
        let result = gateway_verdict("192.168.1.1", &stats(6, &[]));
        assert_eq!(result.status, super::super::DiagnosticStatus::Fail);
        assert!(result.summary.contains("unreachable"));
    }

    #[test]
    fn ok_summary_includes_latency() {
        let result = gateway_verdict("10.0.0.1", &stats(3, &[2.0, 2.0, 2.0]));
        assert!(
            result.summary.contains("2ms"),
            "summary: {}",
            result.summary
        );
    }

    #[test]
    fn unavailable_probe_cannot_activate_gateway_repair() {
        for evidence in [
            ping::PingEvidence::ToolUnavailable,
            ping::PingEvidence::TimedOut,
            ping::PingEvidence::Incomplete,
            ping::PingEvidence::Unparseable,
            ping::PingEvidence::ExecutionFailed,
        ] {
            let result = gateway_verdict("192.0.2.1", &PingStats::unavailable(3, evidence));
            assert_eq!(result.status, super::super::DiagnosticStatus::Skip);
        }
    }
}
