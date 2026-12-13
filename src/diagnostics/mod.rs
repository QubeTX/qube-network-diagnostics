pub mod adapter_hw_stats;
pub mod adapters;
pub mod arp;
pub mod bufferbloat;
pub mod captive_portal;
pub mod connection_states;
pub mod connections;
pub mod dhcp;
pub mod dns;
pub mod dns_benchmark;
pub mod dns_cache;
pub mod firewall;
pub mod gateway;
pub mod interfaces;
pub mod ipv6;
pub mod latency;
#[cfg(any(target_os = "linux", test))]
mod linux_sockets;
pub mod live;
mod runner;
mod topology;
pub use runner::{run_all, run_observed};
pub mod listening_ports;
pub mod mtu;
pub mod nat;
pub mod ntp;
pub mod packet_loss;
pub mod ping;
pub mod ports;
pub mod protocol_stats;
pub mod proxy;
pub mod public_ip;
pub mod reverse_dns;
pub mod route_path;
pub mod routing_table;
pub mod shared_cache;
pub mod speed;
pub mod tls_inspection;
pub mod traffic_counters;
pub mod util;
pub mod vpn;
pub mod wifi;

use serde::Serialize;

use crate::config::Config;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub enum DiagnosticStatus {
    Ok,
    Warn,
    Fail,
    Skip,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticResult {
    pub category: String,
    pub status: DiagnosticStatus,
    pub summary: String,
    pub details: Option<String>,
    /// True when this row was fabricated because the check did not finish
    /// before the wall-clock cap — it is evidence of overall slowness, not of
    /// this specific subsystem failing. The fix flow's triage skips these
    /// rows; the exit code still treats them as Fail. (Additive, v3.4.0+.)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}

impl DiagnosticResult {
    pub fn ok(category: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            category: category.into(),
            status: DiagnosticStatus::Ok,
            summary: summary.into(),
            details: None,
            timed_out: false,
        }
    }

    pub fn warn(category: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            category: category.into(),
            status: DiagnosticStatus::Warn,
            summary: summary.into(),
            details: None,
            timed_out: false,
        }
    }

    pub fn fail(category: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            category: category.into(),
            status: DiagnosticStatus::Fail,
            summary: summary.into(),
            details: None,
            timed_out: false,
        }
    }

    pub fn skip(category: impl Into<String>, summary: impl Into<String>) -> Self {
        Self {
            category: category.into(),
            status: DiagnosticStatus::Skip,
            summary: summary.into(),
            details: None,
            timed_out: false,
        }
    }

    /// A fabricated Fail row for a check that did not finish before the
    /// wall-clock cap. Marked `timed_out` so consumers (the fix flow's
    /// triage, JSON scripters) can tell it apart from a real finding.
    pub fn timed_out_fail(category: impl Into<String>) -> Self {
        Self {
            category: category.into(),
            status: DiagnosticStatus::Fail,
            summary: "Timed out before the check finished".to_string(),
            details: None,
            timed_out: true,
        }
    }

    pub fn with_details(mut self, details: impl Into<String>) -> Self {
        self.details = Some(details.into());
        self
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticResults {
    pub timestamp: String,
    pub adapters: DiagnosticResult,
    pub interfaces: DiagnosticResult,
    pub gateway: DiagnosticResult,
    pub dns: DiagnosticResult,
    pub public_ip: DiagnosticResult,
    pub latency: DiagnosticResult,
    pub speed: DiagnosticResult,
    pub ports: DiagnosticResult,

    // Detailed data for rendering
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface_details: Option<Vec<interfaces::InterfaceInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter_details: Option<Vec<adapters::AdapterInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway_details: Option<gateway::GatewayInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_details: Option<dns::DnsInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_ip_details: Option<public_ip::PublicIpInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latency_details: Option<Vec<latency::LatencyResult>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speed_details: Option<crate::speedtest::SpeedTestResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port_details: Option<Vec<ports::PortResult>>,

    // Technician-mode deep diagnostics
    #[serde(skip_serializing_if = "Option::is_none")]
    pub technician: Option<TechnicianResults>,

    /// True when the wall-clock cap fired mid-run: the rows above are partial
    /// (completed checks are real; unfinished ones carry fabricated
    /// `timed_out` Fail rows). (Additive, v3.4.0+.)
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub timed_out: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct TechnicianResults {
    pub topology_timestamp: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unfinished_checks: Vec<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub interrupted_checks: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arp_table: Option<Vec<arp::ArpEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub routing_table: Option<Vec<routing_table::RouteEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub active_connections: Option<Vec<connections::ConnectionEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub listening_ports: Option<Vec<listening_ports::ListeningPort>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhcp_info: Option<Vec<dhcp::DhcpLease>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub protocol_stats: Option<protocol_stats::ProtocolStatistics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub adapter_hw_stats: Option<Vec<adapter_hw_stats::AdapterHwStat>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub proxy_config: Option<proxy::ProxyConfig>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vpn_info: Option<Vec<vpn::VpnAdapter>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub firewall_info: Option<firewall::FirewallInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_cache: Option<Vec<dns_cache::DnsCacheEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6_info: Option<ipv6::Ipv6Info>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mtu_info: Option<Vec<mtu::MtuInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connection_states: Option<connection_states::ConnectionStates>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bufferbloat: Option<bufferbloat::BufferbloatResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reverse_dns: Option<Vec<reverse_dns::ReverseDnsEntry>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls_inspection: Option<tls_inspection::TlsInspectionResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_counters: Option<Vec<traffic_counters::TrafficCounter>>,

    // ── Exhaustive tech mode additions (v3.4.0+) ──
    #[serde(skip_serializing_if = "Option::is_none")]
    pub route_path: Option<route_path::RoutePath>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packet_loss: Option<Vec<packet_loss::LossResult>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub nat_analysis: Option<nat::NatAnalysis>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub wifi: Option<Vec<wifi::WifiLink>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dns_benchmark: Option<dns_benchmark::DnsBenchmark>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub captive_portal: Option<captive_portal::CaptivePortalResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clock_sync: Option<ntp::ClockSync>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_mtu: Option<mtu::PathMtu>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arp_health: Option<arp::ArpHealth>,
}

/// Wall-clock cap for a full `run_all` pass.
///
/// Diagnostics shell out and resolve hostnames, which on a badly-broken
/// network could still take longer than is useful even though each individual
/// call is bounded. The cap must scale with `--speed-duration`: the
/// diagnostic speed test runs the CF + NDT7 providers sequentially, each
/// doing a download AND an upload for `speed_duration` seconds per direction,
/// so the legitimate speed-test floor is ~`4 * speed_duration` (2 providers ×
/// 2 directions). A fixed 90s would falsely truncate a deliberately long
/// speed test (e.g. `--speed-duration 60`). 30s of headroom covers
/// discovery/latency probes and the non-speed diagnostics; a 90s floor keeps
/// the default/`--fast` behavior unchanged.
pub fn run_all_cap(config: &Config) -> std::time::Duration {
    const RUN_ALL_CAP_FLOOR: std::time::Duration = std::time::Duration::from_secs(90);
    const RUN_ALL_CAP_HEADROOM: u64 = 30;
    /// Extra budget for technician mode's long deep probes: the concurrent
    /// T1 set (≤~30s internal budgets) + traceroute/sustained-loss pair
    /// (≤60s) + the real bufferbloat test (≤35s), plus slack. Every probe is
    /// individually bounded, so the cap stays a pure anti-hang backstop.
    const TECH_DEEP_BUDGET_SECS: u64 = 150;

    let base = if config.skip_speed {
        RUN_ALL_CAP_FLOOR
    } else {
        std::time::Duration::from_secs(
            if config.speed_deep { 300 } else { 90 } + RUN_ALL_CAP_HEADROOM,
        )
        .max(RUN_ALL_CAP_FLOOR)
    };

    if config.is_tech_mode() {
        base + std::time::Duration::from_secs(TECH_DEEP_BUDGET_SECS)
    } else {
        base
    }
}
