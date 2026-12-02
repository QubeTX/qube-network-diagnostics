//! Human-readable views of the serialized core diagnostic details.
//!
//! JSON remains the complete record. These groups deliberately omit compatibility
//! mirrors, inventory counters and absent measurements from the default report.

use std::{collections::BTreeMap, net::IpAddr};

use serde_json::Value;

use crate::diagnostics::{DiagnosticResult, DiagnosticStatus};

pub(crate) struct ReportGroup {
    pub title: String,
    pub rows: Vec<(String, String)>,
}

const OVERVIEW_LINKS: usize = 3;

impl ReportGroup {
    fn new(title: impl AsRef<str>) -> Self {
        Self {
            title: safe(title.as_ref()),
            rows: Vec::new(),
        }
    }

    fn row(&mut self, label: impl AsRef<str>, value: impl AsRef<str>) {
        if !value.as_ref().trim().is_empty() {
            self.rows.push((safe(label.as_ref()), safe(value.as_ref())));
        }
    }
}

/// Values are already safe for either a plain table or a TUI cell. In
/// particular, device names cannot introduce terminal escapes or extra rows.
fn safe(value: &str) -> String {
    super::workspace::sanitize(value).replace('\n', " ")
}

pub(crate) fn groups(key: &str, value: &Value) -> Vec<ReportGroup> {
    match key {
        "adapters" => adapter_groups(value),
        "interfaces" => interface_groups(value),
        "gateway" => gateway_groups(value),
        "dns" => dns_groups(value),
        "public_ip" => public_ip_groups(value),
        "latency" => latency_groups(value),
        "ports" => port_groups(value),
        _ => Vec::new(),
    }
}

/// Healthy overview rows use the measurements. Warnings, failures and skips
/// retain the collector's actionable explanation, including timeout wording.
pub(crate) fn headline(key: &str, value: &Value, status: &DiagnosticResult) -> String {
    if status.status != DiagnosticStatus::Ok || status.timed_out {
        return safe(&status.summary);
    }
    let measured = match key {
        "adapters" => {
            let mut active: Vec<_> = array(value)
                .iter()
                .filter(|v| text(v, "status") == Some("Active"))
                .collect();
            active.sort_by_key(|v| {
                (
                    strings(v.get("gateways")).is_empty(),
                    !matches!(adapter_type(v).as_str(), "Ethernet" | "Wi-Fi" | "Bluetooth"),
                    named(v, "name", ""),
                )
            });
            (!active.is_empty()).then(|| {
                let mut shown = active
                    .iter()
                    .take(OVERVIEW_LINKS)
                    .map(|adapter| {
                        let name = named(adapter, "name", "Adapter");
                        let kind = adapter_type(adapter);
                        let mut parts = vec![name.clone()];
                        if !name.eq_ignore_ascii_case(&kind) {
                            parts.push(kind);
                        }
                        if let Some(rate) = link_rate(adapter) {
                            parts.push(format!("{rate} link"));
                        }
                        parts.join(" · ")
                    })
                    .collect::<Vec<_>>();
                if active.len() > OVERVIEW_LINKS {
                    shown.push(format!("+{} more adapters", active.len() - OVERVIEW_LINKS));
                }
                shown.join("; ")
            })
        }
        "interfaces" => {
            let mut active: Vec<_> = array(value)
                .iter()
                .filter(|v| is_addressed_interface(v))
                .collect();
            active.sort_by_key(|v| {
                (
                    match text(v, "interface_type") {
                        Some("Ethernet" | "Wi-Fi" | "Bluetooth") => 0,
                        Some("VPN/Tunnel") => 1,
                        _ => 2,
                    },
                    named(v, "name", ""),
                )
            });
            // The serialized inventory has no default-route marker. Preserve
            // the collector's uplink/VPN explanation and each named link/IP
            // pair, rather than choosing an arbitrary primary connection.
            (!active.is_empty()).then(|| {
                let mut addresses = active
                    .iter()
                    .take(OVERVIEW_LINKS)
                    .map(|interface| {
                        let mut ips = strings(interface.get("ip_addresses"));
                        ips.sort_by_key(|ip| match ip.parse::<IpAddr>() {
                            Ok(IpAddr::V4(ip)) => (ip.is_link_local(), false, ip.to_string()),
                            Ok(IpAddr::V6(ip)) => {
                                (ip.is_unicast_link_local(), true, ip.to_string())
                            }
                            Err(_) => (true, true, ip.clone()),
                        });
                        format!(
                            "{}: {}",
                            named(interface, "name", "Interface"),
                            abbreviated(&ips, 2)
                        )
                    })
                    .collect::<Vec<_>>();
                if active.len() > OVERVIEW_LINKS {
                    addresses.push(format!(
                        "+{} more interfaces",
                        active.len() - OVERVIEW_LINKS
                    ));
                }
                format!("{} · {}", status.summary, addresses.join("; "))
            })
        }
        "gateway" => text(value, "ip").map(|ip| {
            let mut parts = vec![ip.to_string()];
            if let Some(ms) = number(value, "latency_ms") {
                parts.push(format!("{} ICMP avg", millis(ms)));
            }
            if complete_ping(value) {
                if let Some((sent, received)) = ping_counts(value) {
                    parts.push(format!("{received}/{sent} replies"));
                }
            }
            parts.join(" · ")
        }),
        "dns" => {
            let tests = dns_tests(value);
            let resolved: Vec<_> = tests
                .iter()
                .filter(|v| boolean(v, "resolved") == Some(true))
                .collect();
            if tests.is_empty() {
                None
            } else {
                let mut times: Vec<_> = resolved
                    .iter()
                    .filter_map(|v| number(v, "resolution_time_ms"))
                    .collect();
                times.sort_by(f64::total_cmp);
                let timing = times
                    .get(times.len() / 2)
                    .map(|ms| format!(" · {} median", millis(*ms)))
                    .unwrap_or_default();
                Some(format!(
                    "{}/{} domains resolved{timing}",
                    resolved.len(),
                    tests.len()
                ))
            }
        }
        "public_ip" => text(value, "ip").map(|ip| {
            let mut parts = vec![ip.to_string()];
            if let Some(isp) = text(value, "isp") {
                parts.push(isp.to_string());
            }
            parts.join(" · ")
        }),
        "latency" => {
            let times: Vec<_> = array(value)
                .iter()
                .filter(|v| boolean(v, "reachable") == Some(true))
                .filter_map(|v| number(v, "avg_ms"))
                .collect();
            match times.as_slice() {
                [] => None,
                [ms] => Some(format!("{} ICMP average", millis(*ms))),
                _ => {
                    let min = times.iter().copied().fold(f64::INFINITY, f64::min);
                    let max = times.iter().copied().fold(f64::NEG_INFINITY, f64::max);
                    Some(format!(
                        "ICMP averages {}–{} ms across {} hosts",
                        decimal(min),
                        decimal(max),
                        times.len()
                    ))
                }
            }
        }
        "ports" => {
            let ports = array(value);
            if ports.is_empty() {
                None
            } else {
                let open = ports.iter().filter(|v| port_outcome(v) == "open").count();
                let untested = ports
                    .iter()
                    .filter(|v| port_outcome(v) == "unresolved")
                    .count();
                let note = if untested > 0 {
                    format!(" · {untested} untested (DNS)")
                } else {
                    String::new()
                };
                Some(format!(
                    "{open}/{} TCP services connected{note}",
                    ports.len() - untested
                ))
            }
        }
        _ => None,
    };
    safe(measured.as_deref().unwrap_or(&status.summary))
}

fn adapter_groups(value: &Value) -> Vec<ReportGroup> {
    let mut visible: Vec<_> = array(value)
        .iter()
        .filter(|v| {
            matches!(text(v, "status"), Some("Active" | "Error"))
                || integer(v, "problem_code").is_some_and(|n| n > 0)
        })
        .collect();
    visible.sort_by_key(|v| (text(v, "status") != Some("Active"), named(v, "name", "")));
    let mut result = Vec::new();
    for adapter in visible {
        let name = named(adapter, "name", "Adapter");
        let mut group = ReportGroup::new(&name);
        group.row(
            "Connection",
            format!(
                "{} · {}",
                text(adapter, "status").unwrap_or("Unknown"),
                adapter_type(adapter)
            ),
        );
        if let Some(description) = text(adapter, "description").filter(|d| *d != name) {
            group.row("Hardware", description);
        }
        if boolean(adapter, "has_ip") == Some(false) {
            group.row("IP state", "No address assigned");
        }
        if let Some(rate) = link_rate(adapter) {
            group.row("Link rate", rate);
        }
        if let Some(mac) = text(adapter, "mac_address").filter(|mac| useful_mac(mac)) {
            group.row("MAC", mac);
        }
        group.row("Gateway", joined_strings(adapter.get("gateways"), 4));
        group.row("DNS", joined_strings(adapter.get("dns_servers"), 4));
        if let Some(mtu) = integer(adapter, "mtu").filter(|n| *n > 0) {
            group.row("MTU", format!("{mtu} bytes"));
        }
        if let Some(metric) = integer(adapter, "ipv4_metric") {
            group.row("IPv4 metric", metric.to_string());
        }
        let driver = ["driver_name", "driver_version", "driver_date"]
            .iter()
            .filter_map(|key| text(adapter, key))
            .collect::<Vec<_>>()
            .join(" · ");
        // macOS uses driver_name for its BSD device identifier (e.g. en0).
        group.row("Driver / device", driver);
        if let Some(code) = integer(adapter, "problem_code").filter(|n| *n > 0) {
            group.row("Device problem", format!("Code {code}"));
        }
        result.push(group);
    }
    let mut other = ReportGroup::new("Other adapters");
    let mut by_state: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for adapter in array(value).iter().filter(|v| {
        !matches!(text(v, "status"), Some("Active" | "Error"))
            && integer(v, "problem_code").is_none_or(|n| n == 0)
    }) {
        by_state
            .entry(text(adapter, "status").unwrap_or("Unknown"))
            .or_default()
            .push(named(adapter, "name", "Unnamed adapter"));
    }
    for (state, names) in by_state {
        other.row(state, abbreviated(&names, 4));
    }
    if !other.rows.is_empty() {
        result.push(other);
    }
    result
}

fn adapter_type(value: &Value) -> String {
    let kind = match text(value, "physical_medium") {
        Some("Native802_11" | "WirelessLan") => "Wi-Fi",
        Some("Bluetooth" | "BluetoothPAN") => "Bluetooth",
        Some("Ethernet802_3") => "Ethernet",
        Some("WirelessWan") => "Cellular",
        _ => match text(value, "adapter_type").unwrap_or("Unknown") {
            "Ieee80211" => "Wi-Fi",
            "EthernetCsmacd" => "Ethernet",
            "Tunnel" => "VPN/Tunnel",
            "Ppp" => "PPP",
            other => other,
        },
    };
    kind.to_string()
}

fn link_rate(value: &Value) -> Option<String> {
    let tx = integer(value, "link_speed_mbps").filter(|v| *v > 0);
    let rx = integer(value, "rx_link_speed_mbps").filter(|v| *v > 0);
    match (tx, rx) {
        (Some(tx), Some(rx)) if tx == rx => Some(rate(tx)),
        (Some(tx), Some(rx)) => Some(format!("TX {} / RX {}", rate(tx), rate(rx))),
        (Some(tx), None) => Some(format!("TX {}", rate(tx))),
        (None, Some(rx)) => Some(format!("RX {}", rate(rx))),
        _ => None,
    }
}

fn rate(mbps: u64) -> String {
    if mbps >= 1000 {
        format!("{} Gbps", decimal(mbps as f64 / 1000.0))
    } else {
        format!("{mbps} Mbps")
    }
}

fn interface_groups(value: &Value) -> Vec<ReportGroup> {
    let mut active: Vec<_> = array(value)
        .iter()
        .filter(|v| boolean(v, "is_up") == Some(true) && !is_loopback(v))
        .collect();
    active.sort_by_key(|v| (!is_addressed_interface(v), named(v, "name", "")));
    let mut result = Vec::new();
    for interface in active {
        let mut group = ReportGroup::new(named(interface, "name", "Interface"));
        group.row(
            "Connection",
            format!(
                "Up · {}",
                text(interface, "interface_type").unwrap_or("Unknown type")
            ),
        );
        let addresses = strings(interface.get("ip_addresses"));
        for (label, ipv6) in [("IPv4", false), ("IPv6", true)] {
            let ips: Vec<_> = addresses
                .iter()
                .filter(|ip| ip.contains(':') == ipv6)
                .cloned()
                .collect();
            group.row(label, abbreviated(&ips, 4));
        }
        if addresses.is_empty() {
            group.row("IP state", "No address assigned");
        }
        if let Some(mac) = text(interface, "mac").filter(|mac| useful_mac(mac)) {
            group.row("MAC", mac);
        }
        // rx_bytes/tx_bytes are lifetime counters, not a sampled throughput.
        result.push(group);
    }
    let mut other = ReportGroup::new("Other interfaces");
    for (label, loopback) in [("Down", false), ("Loopback", true)] {
        let names: Vec<_> = array(value)
            .iter()
            .filter(|v| {
                if loopback {
                    is_loopback(v)
                } else {
                    boolean(v, "is_up") != Some(true) && !is_loopback(v)
                }
            })
            .map(|v| named(v, "name", "Unnamed interface"))
            .collect();
        other.row(label, abbreviated(&names, 4));
    }
    if !other.rows.is_empty() {
        result.push(other);
    }
    result
}

fn is_loopback(value: &Value) -> bool {
    text(value, "interface_type") == Some("Loopback")
        || matches!(text(value, "name"), Some("lo" | "lo0"))
}

fn is_addressed_interface(value: &Value) -> bool {
    boolean(value, "is_up") == Some(true)
        && !is_loopback(value)
        && strings(value.get("ip_addresses")).iter().any(|ip| {
            ip.parse::<IpAddr>()
                .is_ok_and(|ip| !ip.is_loopback() && !ip.is_unspecified())
        })
}

fn gateway_groups(value: &Value) -> Vec<ReportGroup> {
    if !value.is_object() {
        return Vec::new();
    }
    let mut group = ReportGroup::new("Default gateway");
    if let Some(ip) = text(value, "ip") {
        group.row("Address", ip);
    }
    if let Some(interface) = text(value, "interface") {
        group.row("Interface", interface);
    }
    group.row("ICMP echo", ping_reading(value, "latency_ms", false));
    vec![group]
}

fn latency_groups(value: &Value) -> Vec<ReportGroup> {
    let mut group = ReportGroup::new("ICMP echo comparison");
    for target in array(value) {
        let host = named(target, "host", "Unknown host");
        let label = match text(target, "label").filter(|label| *label != host) {
            Some(label) => format!("{label} ({host})"),
            None => host,
        };
        group.row(label, ping_reading(target, "avg_ms", true));
    }
    nonempty(group)
}

fn complete_ping(value: &Value) -> bool {
    text(value, "probe_evidence") == Some("complete")
}

fn ping_counts(value: &Value) -> Option<(u64, u64)> {
    let sent = integer(value, "packets_sent")?;
    let received = integer(value, "packets_received")?;
    (sent > 0 && received <= sent).then_some((sent, received))
}

fn ping_reading(value: &Value, average_key: &str, spread: bool) -> String {
    let complete = complete_ping(value);
    let mut parts = Vec::new();
    if let Some(ms) = number(value, average_key) {
        parts.push(format!(
            "{} {}avg",
            millis(ms),
            if complete { "" } else { "observed " }
        ));
    }
    if complete {
        if let Some((sent, received)) = ping_counts(value) {
            let loss = 100.0 * (sent - received) as f64 / sent as f64;
            parts.push(format!(
                "{}% loss ({received}/{sent} replies)",
                decimal(loss)
            ));
        } else if let Some(reachable) = boolean(value, "reachable") {
            parts.push(
                if reachable {
                    "Reply observed"
                } else {
                    "No echo replies"
                }
                .into(),
            );
        }
    } else {
        parts.push(
            match text(value, "probe_evidence") {
                Some("incomplete") => "Partial probe; loss unavailable",
                Some("timed_out") => "Probe timed out; loss unavailable",
                Some("tool_unavailable") => "Ping utility unavailable",
                Some("unparseable") => "Ping output unrecognized; loss unavailable",
                Some("execution_failed") => "Ping could not run; loss unavailable",
                _ => "Probe unavailable",
            }
            .into(),
        );
        if let Some(observed) = integer(value, "echo_replies_observed").filter(|n| *n > 0) {
            parts.push(format!("{observed} replies observed"));
        }
    }
    if spread {
        if let (Some(min), Some(max)) = (number(value, "min_ms"), number(value, "max_ms")) {
            parts.push(format!("{}–{} ms range", decimal(min), decimal(max)));
        }
        if let Some(jitter) = number(value, "jitter_ms") {
            parts.push(format!("{} jitter", millis(jitter)));
        }
    }
    parts.join(" · ")
}

fn dns_tests(value: &Value) -> Vec<&Value> {
    let modern = value.get("resolution_tests").map(array).unwrap_or_default();
    if !modern.is_empty() {
        modern.iter().collect()
    } else {
        value
            .get("resolution_test")
            .filter(|v| v.is_object())
            .into_iter()
            .collect()
    }
}

fn dns_groups(value: &Value) -> Vec<ReportGroup> {
    let mut result = Vec::new();
    let configured: Vec<_> = value
        .get("servers")
        .map(array)
        .unwrap_or_default()
        .iter()
        .filter_map(|server| text(server, "address").map(str::to_string))
        .collect();
    let mut servers = ReportGroup::new("Configured DNS resolvers");
    // DnsServer.reachable is currently a configuration flag, not a probe.
    servers.row("Addresses", abbreviated(&configured, 6));
    if !servers.rows.is_empty() {
        result.push(servers);
    }
    let mut lookups = ReportGroup::new("DNS lookup comparison");
    for test in dns_tests(value) {
        let resolved = boolean(test, "resolved");
        let mut parts = vec![match resolved {
            Some(true) => "Resolved".to_string(),
            Some(false) => "Resolution failed".to_string(),
            None => "Result unavailable".to_string(),
        }];
        if let Some(ms) = number(test, "resolution_time_ms") {
            // Successful time covers that successful lookup attempt; failure
            // time includes retries. Do not call either a server ping.
            parts.push(format!(
                "{} {}",
                millis(ms),
                if resolved == Some(true) {
                    "lookup"
                } else {
                    "elapsed"
                }
            ));
        }
        if resolved == Some(true) {
            let ips = joined_strings(test.get("resolved_ips"), 4);
            if !ips.is_empty() {
                parts.push(ips);
            }
        }
        lookups.row(named(test, "domain", "Unknown domain"), parts.join(" · "));
    }
    if !lookups.rows.is_empty() {
        result.push(lookups);
    }
    result
}

fn public_ip_groups(value: &Value) -> Vec<ReportGroup> {
    if !value.is_object() {
        return Vec::new();
    }
    let mut group = ReportGroup::new("Public internet address");
    if let Some(ip) = text(value, "ip") {
        group.row("Public IP", ip);
    }
    if let Some(ms) = number(value, "lookup_time_ms") {
        group.row("IP lookup", millis(ms));
    }
    let location: Vec<_> = ["city", "region", "country"]
        .iter()
        .filter_map(|key| text(value, key).map(str::to_string))
        .collect();
    group.row("Approx. location", abbreviated(&location, 3));
    if let Some(isp) = text(value, "isp") {
        group.row("ISP", isp);
    }
    if let Some(org) = text(value, "org").filter(|org| Some(*org) != text(value, "isp")) {
        group.row("Organization", org);
    }
    if let Some(behind_nat) = boolean(value, "behind_nat") {
        group.row(
            "Address comparison",
            if behind_nat {
                "Public IP differs from local addresses; NAT possible"
            } else {
                "Public IP matches a local address"
            },
        );
    }
    nonempty(group)
}

fn port_outcome(value: &Value) -> &str {
    text(value, "outcome").unwrap_or_else(|| match boolean(value, "open") {
        Some(true) => "open",
        Some(false) => "blocked",
        None => "unknown",
    })
}

fn port_groups(value: &Value) -> Vec<ReportGroup> {
    let mut group = ReportGroup::new("TCP connection comparison");
    for port in array(value) {
        let service = named(port, "service", "Service");
        let label = integer(port, "port")
            .map(|number| format!("{service} · TCP {number}"))
            .unwrap_or(service);
        let outcome = port_outcome(port);
        let mut parts = vec![match outcome {
            "open" => "Connected".to_string(),
            "blocked" => "No TCP connection".to_string(),
            "unresolved" => "Untested: DNS unavailable".to_string(),
            _ => "Result unavailable".to_string(),
        }];
        if let Some(host) = text(port, "host") {
            parts.push(host.to_string());
        }
        if outcome == "open" {
            if let Some(ms) = number(port, "latency_ms") {
                parts.push(format!("{} connect", millis(ms)));
            }
        }
        group.row(label, parts.join(" · "));
    }
    nonempty(group)
}

fn nonempty(group: ReportGroup) -> Vec<ReportGroup> {
    if group.rows.is_empty() {
        Vec::new()
    } else {
        vec![group]
    }
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key)?.as_str().filter(|s| !s.trim().is_empty())
}

fn named(value: &Value, key: &str, fallback: &str) -> String {
    text(value, key).unwrap_or(fallback).to_string()
}

fn number(value: &Value, key: &str) -> Option<f64> {
    value
        .get(key)?
        .as_f64()
        .filter(|n| n.is_finite() && *n >= 0.0)
}

fn integer(value: &Value, key: &str) -> Option<u64> {
    value.get(key)?.as_u64()
}

fn boolean(value: &Value, key: &str) -> Option<bool> {
    value.get(key)?.as_bool()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    let mut result = Vec::new();
    for item in value.map(array).unwrap_or_default() {
        if let Some(item) = item.as_str().filter(|item| !item.trim().is_empty()) {
            if !result.iter().any(|existing| existing == item) {
                result.push(item.to_string());
            }
        }
    }
    result
}

fn joined_strings(value: Option<&Value>, limit: usize) -> String {
    abbreviated(&strings(value), limit)
}

fn abbreviated(values: &[String], limit: usize) -> String {
    let mut shown: Vec<_> = values.iter().take(limit).cloned().collect();
    if values.len() > limit {
        shown.push(format!("+{} more", values.len() - limit));
    }
    shown.join(", ")
}

fn useful_mac(mac: &str) -> bool {
    mac.chars().any(|c| c.is_ascii_hexdigit() && c != '0')
}

fn decimal(value: f64) -> String {
    format!("{value:.1}")
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn millis(value: f64) -> String {
    if value > 0.0 && value < 0.1 {
        "<0.1 ms".to_string()
    } else {
        format!("{} ms", decimal(value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{
        dns::{DnsInfo, DnsResolutionTest, DnsServer},
        gateway::GatewayInfo,
        interfaces::InterfaceInfo,
        latency::LatencyResult,
        ping::PingEvidence,
        ports::{PortOutcome, PortResult},
        public_ip::PublicIpInfo,
    };
    use serde_json::json;

    fn rendered(groups: &[ReportGroup]) -> String {
        groups
            .iter()
            .map(|g| {
                format!(
                    "{}\n{}",
                    g.title,
                    g.rows
                        .iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn dns_uses_all_domains_once_and_does_not_claim_resolver_reachability() {
        let test = DnsResolutionTest {
            domain: "example.test".into(),
            resolved: true,
            resolution_time_ms: 8.5,
            resolved_ips: vec!["192.0.2.1".into(), "192.0.2.1".into()],
        };
        let info = DnsInfo {
            servers: vec![DnsServer {
                address: "192.0.2.53".into(),
                reachable: true,
                latency_ms: None,
            }],
            resolution_test: Some(test.clone()),
            resolution_tests: vec![
                test,
                DnsResolutionTest {
                    domain: "other.test".into(),
                    resolved: false,
                    resolution_time_ms: 10500.0,
                    resolved_ips: vec![],
                },
            ],
        };
        let output = rendered(&groups("dns", &serde_json::to_value(info).unwrap()));
        assert_eq!(output.matches("example.test").count(), 1);
        assert_eq!(output.matches("192.0.2.1").count(), 1);
        assert!(output.contains("8.5 ms lookup"));
        assert!(output.contains("10500 ms elapsed"));
        assert!(!output.contains("reachable"));
        assert!(!output.contains("latency"));
    }

    #[test]
    fn dns_legacy_probe_is_used_only_when_modern_list_is_empty() {
        let value = json!({"resolution_test":{"domain":"legacy.test","resolved":true,"resolution_time_ms":3.0,"resolved_ips":[]},"resolution_tests":[]});
        assert!(rendered(&groups("dns", &value)).contains("legacy.test"));
        assert!(
            headline("dns", &value, &DiagnosticResult::ok("DNS", "fine")).contains("3 ms median")
        );
    }

    #[test]
    fn partial_ping_retains_observed_timing_without_fabricating_loss() {
        let target = LatencyResult {
            host: "192.0.2.1".into(),
            label: "Test host".into(),
            reachable: Some(true),
            min_ms: Some(7.0),
            avg_ms: Some(8.0),
            max_ms: Some(9.0),
            jitter_ms: Some(2.0),
            packet_loss: None,
            packets_requested: 6,
            packets_sent: Some(2),
            packets_received: Some(2),
            echo_replies_observed: 2,
            probe_evidence: PingEvidence::Incomplete,
        };
        let value = serde_json::to_value(vec![target]).unwrap();
        let output = rendered(&groups("latency", &value));
        assert!(output.contains("8 ms observed avg"));
        assert!(output.contains("Partial probe; loss unavailable"));
        assert!(output.contains("2 replies observed"));
        assert!(!output.contains("% loss"));
        assert!(!output.contains("6 replies"));
    }

    #[test]
    fn absent_ping_measurements_do_not_become_zero_or_failed_reachability() {
        let gateway = GatewayInfo {
            ip: "192.0.2.254".into(),
            reachable: None,
            latency_ms: None,
            interface: None,
            packets_requested: 3,
            packets_sent: None,
            packets_received: None,
            echo_replies_observed: 0,
            probe_evidence: PingEvidence::ToolUnavailable,
        };
        let output = rendered(&groups("gateway", &serde_json::to_value(gateway).unwrap()));
        assert!(output.contains("Ping utility unavailable"));
        assert!(!output.contains("0 ms"));
        assert!(!output.contains("% loss"));
        assert!(!output.contains("No echo replies"));
    }

    #[test]
    fn completed_no_reply_probe_preserves_measured_loss() {
        let value = json!({"ip":"192.0.2.254","reachable":false,"latency_ms":null,"packets_sent":6,"packets_received":0,"probe_evidence":"complete","echo_replies_observed":0});
        let output = rendered(&groups("gateway", &value));
        assert!(output.contains("100% loss (0/6 replies)"));
        assert!(!output.contains("0 ms"));
    }

    #[test]
    fn tcp_ports_do_not_promote_dns_failures_to_blocking_or_zero_latency() {
        let ports = vec![
            PortResult {
                port: 443,
                service: "HTTPS".into(),
                host: "192.0.2.1".into(),
                open: true,
                outcome: PortOutcome::Open,
                latency_ms: Some(12.5),
            },
            PortResult {
                port: 22,
                service: "SSH".into(),
                host: "example.test".into(),
                open: false,
                outcome: PortOutcome::Unresolved,
                latency_ms: None,
            },
        ];
        let value = serde_json::to_value(ports).unwrap();
        let output = rendered(&groups("ports", &value));
        assert!(output.contains("HTTPS · TCP 443: Connected · 192.0.2.1 · 12.5 ms connect"));
        assert!(output.contains("SSH · TCP 22: Untested: DNS unavailable"));
        assert!(!output.contains("0 ms"));
        assert_eq!(
            headline("ports", &value, &DiagnosticResult::ok("Ports", "fine")),
            "1/1 TCP services connected · 1 untested (DNS)"
        );
    }

    #[test]
    fn public_address_preserves_facts_and_labels_nat_as_a_hint() {
        let ip = PublicIpInfo {
            ip: "203.0.113.5".into(),
            lookup_time_ms: 42.0,
            city: None,
            region: Some("Test region".into()),
            country: Some("Test country".into()),
            isp: Some("Test ISP".into()),
            org: Some("Test ISP".into()),
            behind_nat: true,
        };
        let output = rendered(&groups("public_ip", &serde_json::to_value(ip).unwrap()));
        assert!(output.contains("Approx. location: Test region, Test country"));
        assert!(output.contains("NAT possible"));
        assert!(!output.contains("Behind NAT: Yes"));
        assert!(!output.contains("Organization"));
        assert!(!output.contains("City"));
    }

    #[test]
    fn interfaces_prioritize_connections_and_hide_lifetime_counters() {
        let interfaces = vec![
            InterfaceInfo {
                name: "Dormant tunnel".into(),
                mac: "00:00:00:00:00:00".into(),
                ip_addresses: vec![],
                is_up: false,
                interface_type: "VPN/Tunnel".into(),
                rx_bytes: 9999999,
                tx_bytes: 9999999,
            },
            InterfaceInfo {
                name: "Ethernet".into(),
                mac: "02:00:00:00:00:01".into(),
                ip_addresses: vec!["192.0.2.5".into(), "2001:db8::5".into()],
                is_up: true,
                interface_type: "Ethernet".into(),
                rx_bytes: 12345,
                tx_bytes: 67890,
            },
        ];
        let value = serde_json::to_value(interfaces).unwrap();
        let sections = groups("interfaces", &value);
        assert_eq!(sections[0].title, "Ethernet");
        let output = rendered(&sections);
        assert!(output.contains("IPv4: 192.0.2.5"));
        assert!(output.contains("Down: Dormant tunnel"));
        assert!(!output.contains("9999999"));
        assert!(!output.contains("00:00:00:00:00:00"));
    }

    #[test]
    fn multi_interface_overview_retains_every_named_address_pair() {
        let value = json!([
            {"name":"Wi-Fi","is_up":true,"interface_type":"Wi-Fi","ip_addresses":["fe80::5","192.0.2.5","2001:db8::5"]},
            {"name":"Work tunnel","is_up":true,"interface_type":"VPN/Tunnel","ip_addresses":["198.51.100.5"]},
            {"name":"Dormant","is_up":false,"interface_type":"Ethernet","ip_addresses":["203.0.113.5"]}
        ]);
        let output = headline(
            "interfaces",
            &value,
            &DiagnosticResult::ok("Network", "Connected via VPN over Wi-Fi"),
        );
        assert!(output.contains("Connected via VPN over Wi-Fi"));
        assert!(output.contains("Wi-Fi: 192.0.2.5, 2001:db8::5"));
        assert!(output.contains("Work tunnel: 198.51.100.5"));
        assert!(!output.contains("Dormant"));
    }

    #[test]
    fn multi_adapter_overview_retains_named_link_rates_instead_of_only_a_count() {
        let value = json!([
            {"name":"Ethernet","status":"Active","adapter_type":"EthernetCsmacd","link_speed_mbps":1000,"rx_link_speed_mbps":1000},
            {"name":"Wi-Fi","status":"Active","adapter_type":"Ieee80211","link_speed_mbps":1200,"rx_link_speed_mbps":1200}
        ]);
        let output = headline(
            "adapters",
            &value,
            &DiagnosticResult::ok("Adapters", "2 active"),
        );
        assert!(output.contains("Ethernet · 1 Gbps link"));
        assert!(output.contains("Wi-Fi · 1.2 Gbps link"));
        assert!(!output.contains("Ethernet · Ethernet"));
    }

    #[test]
    fn large_overview_link_inventories_are_bounded_and_keep_physical_links_first() {
        let value = (0..30).map(|n| json!({"name":format!("Tunnel {n:02}"),"is_up":true,"interface_type":"VPN/Tunnel","ip_addresses":[format!("192.0.2.{}",n+1)]})).chain(std::iter::once(json!({"name":"Wi-Fi","is_up":true,"interface_type":"Wi-Fi","ip_addresses":["198.51.100.5"]}))).collect::<Vec<_>>();
        let output = headline(
            "interfaces",
            &json!(value),
            &DiagnosticResult::ok("Network", "Connected"),
        );
        assert!(output.contains("Wi-Fi: 198.51.100.5"));
        assert!(output.contains("+28 more interfaces"));
        assert!(!output.contains("Tunnel 02:"));
        assert!(output.len() < 230);

        let adapters = (0..20).map(|n| json!({"name":format!("Adapter {n:02}"),"status":"Active","adapter_type":"EthernetCsmacd"})).collect::<Vec<_>>();
        let output = headline(
            "adapters",
            &json!(adapters),
            &DiagnosticResult::ok("Adapters", "Connected"),
        );
        assert!(output.contains("+17 more adapters"));
        assert!(!output.contains("Adapter 03"));
    }

    #[test]
    fn active_adapters_and_device_errors_remain_prominent() {
        let value = json!([{"name":"Idle","status":"Disabled","adapter_type":"EthernetCsmacd","has_ip":false}, {"name":"Broken","status":"Error","adapter_type":"EthernetCsmacd","problem_code":43}, {"name":"Wireless","description":"Radio","status":"Active","adapter_type":"Ieee80211","has_ip":true,"link_speed_mbps":2400,"rx_link_speed_mbps":1200,"mtu":1500,"problem_code":0}]);
        let sections = groups("adapters", &value);
        assert_eq!(sections[0].title, "Wireless");
        let output = rendered(&sections);
        assert!(output.contains("TX 2.4 Gbps / RX 1.2 Gbps"));
        assert!(output.contains("Device problem: Code 43"));
        assert!(output.contains("Disabled: Idle"));
        assert!(!output.contains("Code 0"));
    }

    #[test]
    fn all_native_inactive_adapter_states_are_retained_in_collapsed_inventory() {
        let value = json!([
            {"name":"Unplugged Ethernet","status":"No Cable"},
            {"name":"Sleeping radio","status":"Standby"},
            {"name":"Missing adapter","status":"Not Present"},
            {"name":"Offline adapter","status":"Down"}
        ]);
        let output = rendered(&groups("adapters", &value));
        assert!(output.contains("No Cable: Unplugged Ethernet"));
        assert!(output.contains("Standby: Sleeping radio"));
        assert!(output.contains("Not Present: Missing adapter"));
        assert!(output.contains("Down: Offline adapter"));
    }

    #[test]
    fn non_ok_overview_reasons_survive_healthy_looking_details() {
        let value = json!({"ip":"192.0.2.254","latency_ms":2.0});
        for status in [
            DiagnosticResult::warn("Gateway", "Intermittent replies"),
            DiagnosticResult::fail("Gateway", "No default gateway detected"),
            DiagnosticResult::skip("Gateway", "Ping utility unavailable"),
            DiagnosticResult::timed_out_fail("Gateway"),
        ] {
            assert_eq!(headline("gateway", &value, &status), status.summary);
        }
    }

    #[test]
    fn all_exported_strings_are_safe_for_plain_terminal_output() {
        let value = json!([{"name":"bad\u{1b}[2J\nrow\u{202e}","status":"Active","adapter_type":"Ethernet","description":"\u{9b}31m"}]);
        let sections = groups("adapters", &value);
        for group in &sections {
            for item in
                std::iter::once(&group.title).chain(group.rows.iter().flat_map(|(k, v)| [k, v]))
            {
                assert!(!item.chars().any(char::is_control));
                assert!(!item.contains('\u{202e}'));
            }
        }
        let text = headline(
            "adapters",
            &value,
            &DiagnosticResult::ok("Adapters", "fine"),
        );
        assert!(text.contains("\\u{1b}"));
        assert!(!text.contains('\n'));
    }

    #[test]
    fn empty_and_unknown_sections_produce_no_placeholder_measurements() {
        for key in [
            "adapters",
            "interfaces",
            "gateway",
            "dns",
            "public_ip",
            "latency",
            "ports",
            "speed",
        ] {
            assert!(groups(key, &Value::Null).is_empty());
        }
        assert!(groups("speed", &json!({"download_mbps":0.0})).is_empty());
        assert_eq!(
            headline(
                "speed",
                &Value::Null,
                &DiagnosticResult::ok("Speed", "No estimate available")
            ),
            "No estimate available"
        );
    }
}
