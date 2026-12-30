//! Human summaries of the serialized collectors shared by text and TUI reports.
//! Keep collection evidence distinct from defaults, estimates and compatibility
//! mirrors. Long inventories belong in the raw view, rather than the first view.
use std::collections::BTreeMap;

use serde_json::Value;

use super::core_readings::ReportGroup;

const PREVIEW: usize = 5;
const ENTITIES: usize = 4;

pub(crate) fn groups(key: &str, value: &Value) -> Vec<ReportGroup> {
    if value.is_null() {
        return vec![group(
            "Collection",
            [(
                "Availability",
                "Unavailable, unsupported, or skipped for this scan.",
            )],
        )];
    }
    let mut output = match key {
        "arp_table" => arp(value),
        "routing_table" => routes(value),
        "active_connections" => connections(value),
        "listening_ports" => listeners(value),
        "dhcp_info" => dhcp(value),
        "protocol_stats" => protocols(value),
        "adapter_hw_stats" => hardware(value),
        "proxy_config" => proxy(value),
        "vpn_info" => vpn(value),
        "firewall_info" => firewall(value),
        "dns_cache" => dns_cache(value),
        "ipv6_info" => ipv6(value),
        "mtu_info" => mtu(value),
        "connection_states" => states(value),
        "reverse_dns" => reverse_dns(value),
        "tls_inspection" => tls(value),
        "traffic_counters" => traffic(value),
        "wifi" => wifi(value),
        "dns_benchmark" => dns_benchmark(value),
        "captive_portal" => portal(value),
        "clock_sync" => clock(value),
        "route_path" => route_path(value),
        "packet_loss" => packet_loss(value),
        "path_mtu" => path_mtu(value),
        "nat_analysis" => nat(value),
        "arp_health" => arp_health(value),
        "bufferbloat" => bufferbloat(value),
        "speed" => speed(value),
        _ => Vec::new(),
    };
    let mut raw_hint_shown = false;
    for g in &mut output {
        for (label, value) in &mut g.rows {
            if label == "More" && !raw_hint_shown {
                value.push_str(" Full data: r in the TUI or --json.");
                raw_hint_shown = true;
            }
        }
    }
    output
}

fn group<const N: usize>(title: &str, rows: [(&str, &str); N]) -> ReportGroup {
    ReportGroup {
        title: title.to_string(),
        rows: rows
            .into_iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect(),
    }
}

fn empty_group(title: impl Into<String>) -> ReportGroup {
    ReportGroup {
        title: bounded(&safe(&title.into())),
        rows: Vec::new(),
    }
}

fn row(g: &mut ReportGroup, label: impl Into<String>, value: impl Into<String>) {
    let value = value.into();
    if !value.is_empty() {
        g.rows
            .push((bounded(&safe(&label.into())), bounded(&safe(&value))));
    }
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(str::to_string)
}

fn name(v: &Value, key: &str, fallback: &str) -> String {
    text(v, key).unwrap_or_else(|| fallback.to_string())
}

fn num(v: &Value, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64).filter(|n| n.is_finite())
}

fn count(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(Value::as_u64)
}

fn flag(v: &Value, key: &str) -> Option<bool> {
    v.get(key).and_then(Value::as_bool)
}

fn items(v: &Value) -> &[Value] {
    v.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn list<'a>(v: &'a Value, key: &str) -> &'a [Value] {
    v.get(key).map(items).unwrap_or_default()
}

fn field(g: &mut ReportGroup, v: &Value, key: &str, label: &str) {
    if let Some(s) = text(v, key) {
        row(g, label, s);
    }
}

fn unit(g: &mut ReportGroup, v: &Value, key: &str, label: &str, suffix: &str) {
    if let Some(n) = num(v, key) {
        row(g, label, format!("{} {suffix}", decimal(n)));
    }
}

fn tally(g: &mut ReportGroup, v: &Value, key: &str, label: &str) {
    if let Some(n) = count(v, key) {
        row(g, label, n.to_string());
    }
}

fn decimal(n: f64) -> String {
    if n.abs() >= 1000.0 || n.fract() == 0.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}")
    }
}

fn bytes(n: u64) -> String {
    let mut value = n as f64;
    let units = ["B", "KiB", "MiB", "GiB", "TiB", "PiB", "EiB"];
    let mut index = 0;
    while value >= 1024.0 && index + 1 < units.len() {
        value /= 1024.0;
        index += 1;
    }
    format!("{} {}", decimal(value), units[index])
}

fn bounded(s: &str) -> String {
    if s.chars().count() <= 260 {
        s.to_string()
    } else {
        format!(
            "{}… (full value in raw view or --json)",
            s.chars().take(220).collect::<String>()
        )
    }
}

fn safe(value: &str) -> String {
    super::workspace::sanitize(value).replace('\n', " ")
}

fn omitted(g: &mut ReportGroup, total: usize, shown: usize, noun: &str) {
    if total > shown {
        row(g, "More", format!("{} more {noun}.", total - shown));
    }
}

fn inventory(title: &str, total: usize, noun: &str) -> ReportGroup {
    let mut g = empty_group(title);
    row(&mut g, "Collected", format!("{total} {noun}"));
    g
}

fn assessment(v: &Value, title: &str) -> ReportGroup {
    let mut g = empty_group(title);
    row(
        &mut g,
        "Finding",
        name(v, "assessment", "No assessment available"),
    );
    g
}

fn combine(parts: impl IntoIterator<Item = Option<String>>) -> String {
    parts
        .into_iter()
        .flatten()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn fmt_unit(v: &Value, key: &str, suffix: &str) -> Option<String> {
    num(v, key).map(|n| format!("{} {suffix}", decimal(n)))
}

fn named_counts<'a>(
    values: impl IntoIterator<Item = &'a Value>,
    key: &str,
    fallback: &str,
) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::<String, usize>::new();
    for v in values {
        *counts.entry(name(v, key, fallback)).or_default() += 1;
    }
    let mut counts = counts.into_iter().collect::<Vec<_>>();
    counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    counts
}

fn summarize_counts(g: &mut ReportGroup, label: &str, values: &[(String, usize)]) {
    if !values.is_empty() {
        let mut summary = values
            .iter()
            .take(PREVIEW)
            .map(|(k, n)| format!("{k}: {n}"))
            .collect::<Vec<_>>()
            .join(", ");
        if values.len() > PREVIEW {
            summary.push_str(&format!("; {} more categories", values.len() - PREVIEW));
        }
        row(g, label, summary);
    }
}

fn arp(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        let ip = name(e, "ip", "");
        let mac = name(e, "mac", "").to_ascii_lowercase();
        let pseudo = mac.starts_with("ff")
            || mac.starts_with("01")
            || ip.starts_with("224.")
            || ip.starts_with("239.");
        (
            pseudo,
            !name(e, "entry_type", "").eq_ignore_ascii_case("dynamic"),
            ip,
        )
    });
    let mut g = inventory("Local neighbors", entries.len(), "neighbor entries");
    summarize_counts(
        &mut g,
        "Types",
        &named_counts(entries.iter().copied(), "entry_type", "Unknown"),
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "ip", "Unknown address"),
            combine([text(e, "mac"), text(e, "interface"), text(e, "entry_type")]),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "neighbors");
    vec![g]
}

fn routes(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    let is_default = |e: &Value| {
        matches!(
            text(e, "destination").as_deref(),
            Some("default" | "0.0.0.0" | "0.0.0.0/0" | "::/0")
        )
    };
    entries.sort_by_key(|e| {
        (
            !is_default(e),
            count(e, "metric").unwrap_or(u64::MAX),
            name(e, "destination", ""),
        )
    });
    let mut g = inventory("Routes", entries.len(), "routes");
    row(
        &mut g,
        "Default routes",
        entries.iter().filter(|e| is_default(e)).count().to_string(),
    );
    for e in entries.iter().take(PREVIEW) {
        let destination = if is_default(e) {
            "Default".to_string()
        } else {
            name(e, "destination", "Unknown destination")
        };
        row(
            &mut g,
            destination,
            combine([
                text(e, "gateway").map(|s| format!("via {s}")),
                text(e, "interface").map(|s| format!("on {s}")),
                text(e, "mask").map(|s| format!("mask {s}")),
                count(e, "metric").map(|n| format!("metric {n}")),
                text(e, "flags").map(|s| format!("flags {s}")),
            ]),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "routes");
    vec![g]
}

fn process(v: &Value) -> String {
    match (text(v, "process_name"), count(v, "pid")) {
        (Some(s), Some(pid)) => format!("{s} (PID {pid})"),
        (Some(s), None) => s,
        (None, Some(pid)) => format!("PID {pid}"),
        _ => "Process unavailable".to_string(),
    }
}

fn connections(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    let state_rank = |e: &Value| match name(e, "state", "").to_ascii_uppercase().as_str() {
        "SYN_SENT" | "CLOSE_WAIT" => 0,
        "ESTABLISHED" => 1,
        "TIME_WAIT" => 3,
        "LISTEN" | "LISTENING" => 4,
        _ => 2,
    };
    entries.sort_by_key(|e| (state_rank(e), process(e), name(e, "remote_addr", "")));
    let mut g = inventory("Connection snapshot", entries.len(), "sockets");
    summarize_counts(
        &mut g,
        "States",
        &named_counts(entries.iter().copied(), "state", "No TCP state"),
    );
    summarize_counts(
        &mut g,
        "Processes",
        &named_counts(entries.iter().copied(), "process_name", "Name unavailable"),
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            process(e),
            format!(
                "{} {} → {}{}",
                name(e, "protocol", "Protocol unknown"),
                name(e, "local_addr", "Local address unknown"),
                name(e, "remote_addr", "Remote address unknown"),
                text(e, "state")
                    .map(|s| format!(" · {s}"))
                    .unwrap_or_default()
            ),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "sockets");
    vec![g]
}

fn local_only(v: &Value) -> bool {
    let address = name(v, "address", "");
    address.starts_with("127.") || matches!(address.as_str(), "::1" | "[::1]")
}

fn listeners(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        (
            local_only(e),
            count(e, "port").unwrap_or(u64::MAX),
            process(e),
        )
    });
    let mut g = inventory("Listening services", entries.len(), "listeners");
    row(
        &mut g,
        "Bind scope",
        format!(
            "{} loopback-only; {} other binds (firewall reachability not tested)",
            entries.iter().filter(|e| local_only(e)).count(),
            entries.iter().filter(|e| !local_only(e)).count()
        ),
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            format!(
                "{} {}",
                name(e, "protocol", "Protocol unknown"),
                count(e, "port")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "port unknown".to_string())
            ),
            format!(
                "{} · {}",
                name(e, "address", "Bind address unavailable"),
                process(e)
            ),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "listeners");
    vec![g]
}

fn dhcp(v: &Value) -> Vec<ReportGroup> {
    let entries = items(v);
    let mut output = vec![inventory(
        "Address assignment",
        entries.len(),
        "interface records",
    )];
    for e in entries.iter().take(ENTITIES) {
        let mut g = empty_group(name(e, "interface", "Interface name unavailable"));
        row(
            &mut g,
            "Method",
            if flag(e, "dhcp_enabled") == Some(true) {
                "DHCP reported"
            } else {
                "DHCP not confirmed by this record"
            },
        );
        field(&mut g, e, "ip_address", "Address");
        field(&mut g, e, "subnet_mask", "Subnet mask");
        field(&mut g, e, "default_gateway", "Gateway");
        field(&mut g, e, "dhcp_server", "DHCP server");
        field(&mut g, e, "lease_obtained", "Lease obtained");
        // macOS stores a lease duration here, whereas Windows stores a date.
        field(&mut g, e, "lease_expires", "Lease timing");
        output.push(g);
    }
    omitted(&mut output[0], entries.len(), ENTITIES, "interface records");
    output
}

fn protocols(v: &Value) -> Vec<ReportGroup> {
    let mut output = vec![group(
        "Protocol counters",
        [(
            "Scope",
            "Cumulative OS counters; no interval or rate measured.",
        )],
    )];
    if v.get("tcp").is_none() {
        output.push(group("TCP", [("Counters", "Unavailable")]));
    }
    for (key, title, fields) in [
        (
            "tcp",
            "TCP",
            &[
                ("current_connections", "Current connections"),
                ("failed_connections", "Failed connections"),
                ("reset_connections", "Reset connections"),
                ("segments_retransmitted", "Retransmitted segments"),
                ("segments_received", "Received segments"),
                ("segments_sent", "Sent segments"),
            ][..],
        ),
        (
            "udp",
            "UDP",
            &[
                ("receive_errors", "Receive errors"),
                ("no_port_errors", "No-port errors"),
                ("datagrams_received", "Received datagrams"),
                ("datagrams_sent", "Sent datagrams"),
            ][..],
        ),
        (
            "icmp",
            "ICMP",
            &[
                ("errors_received", "Received errors"),
                ("errors_sent", "Sent errors"),
                ("messages_received", "Received messages"),
                ("messages_sent", "Sent messages"),
            ][..],
        ),
    ] {
        if let Some(p) = v.get(key) {
            let mut g = empty_group(title);
            for (field, label) in fields {
                tally(&mut g, p, field, label);
            }
            if !g.rows.is_empty() {
                output.push(g);
            }
        }
    }
    output
}

fn total_traffic(v: &Value) -> u64 {
    count(v, "rx_bytes")
        .unwrap_or(0)
        .saturating_add(count(v, "tx_bytes").unwrap_or(0))
}

fn hardware(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        (
            std::cmp::Reverse(
                count(e, "rx_errors")
                    .unwrap_or(0)
                    .saturating_add(count(e, "tx_errors").unwrap_or(0)),
            ),
            std::cmp::Reverse(total_traffic(e)),
            name(e, "name", ""),
        )
    });
    let mut overview = inventory("Adapter counters", entries.len(), "adapters");
    row(
        &mut overview,
        "Scope",
        "Cumulative OS counters, not a live transfer rate.",
    );
    omitted(&mut overview, entries.len(), ENTITIES, "adapters");
    let mut output = vec![overview];
    for e in entries.iter().take(ENTITIES) {
        let mut g = empty_group(name(e, "name", "Adapter name unavailable"));
        row(
            &mut g,
            "Link",
            combine([text(e, "link_speed"), text(e, "duplex")]),
        );
        for (key, label) in [("rx_bytes", "Received"), ("tx_bytes", "Sent")] {
            if let Some(n) = count(e, key) {
                row(&mut g, label, bytes(n));
            }
        }
        row(
            &mut g,
            "Packets",
            combine([
                count(e, "rx_packets").map(|n| format!("{n} received")),
                count(e, "tx_packets").map(|n| format!("{n} sent")),
            ]),
        );
        row(
            &mut g,
            "Errors",
            combine([
                count(e, "rx_errors").map(|n| format!("{n} receive")),
                count(e, "tx_errors").map(|n| format!("{n} transmit")),
            ]),
        );
        output.push(g);
    }
    output
}

fn proxy(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group("Proxy settings");
    let configured = ["http_proxy", "https_proxy", "socks_proxy", "pac_url"]
        .iter()
        .any(|key| text(v, key).is_some());
    row(
        &mut g,
        "Configuration",
        if configured {
            "Explicit proxy settings collected"
        } else {
            "No explicit proxy settings collected"
        },
    );
    for (key, label) in [
        ("http_proxy", "HTTP"),
        ("https_proxy", "HTTPS"),
        ("socks_proxy", "SOCKS"),
        ("pac_url", "PAC script"),
        ("no_proxy", "Bypass hosts"),
    ] {
        field(&mut g, v, key, label);
    }
    row(
        &mut g,
        "PAC fetch",
        match flag(v, "pac_reachable") {
            Some(true) => "Successful",
            Some(false) => "Failed",
            None => "Not measured",
        },
    );
    if let Some(n) = count(v, "pac_size_bytes") {
        row(&mut g, "PAC size", bytes(n));
    }
    row(
        &mut g,
        "WPAD DNS",
        match flag(v, "wpad_dns_detected") {
            Some(true) => "Auto-discovery name resolves",
            Some(false) => "Auto-discovery name did not resolve",
            None => "Not measured",
        },
    );
    vec![g]
}

fn vpn(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        (
            !name(e, "status", "").eq_ignore_ascii_case("up"),
            name(e, "name", ""),
        )
    });
    let mut g = inventory("VPN adapters", entries.len(), "VPN-like adapters");
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "name", "Unnamed VPN adapter"),
            combine([
                text(e, "status"),
                text(e, "vendor"),
                text(e, "adapter_type"),
                text(e, "ip_address"),
                text(e, "interface_name"),
                (flag(e, "is_enterprise") == Some(true))
                    .then(|| "Enterprise; protected from automatic disable".to_string()),
            ]),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "VPN adapters");
    vec![g]
}

fn firewall(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group("Firewall policy");
    row(
        &mut g,
        "Reported status",
        name(v, "summary", "Firewall status unavailable"),
    );
    let profiles = list(v, "profiles");
    for p in profiles.iter().take(PREVIEW) {
        let state = if name(p, "name", "").eq_ignore_ascii_case("iptables") {
            None // rule count does not prove firewall policy is enabled/disabled
        } else {
            flag(p, "enabled").map(|yes| {
                if yes {
                    "Enabled".to_string()
                } else {
                    "Disabled".to_string()
                }
            })
        };
        row(
            &mut g,
            name(p, "name", "Unnamed profile"),
            combine([
                state,
                text(p, "default_inbound").map(|s| format!("inbound {s}")),
                text(p, "default_outbound").map(|s| format!("outbound {s}")),
            ]),
        );
    }
    if profiles.is_empty() {
        row(
            &mut g,
            "Profiles",
            "No policy details collected; protection is not established.",
        );
    }
    omitted(&mut g, profiles.len(), PREVIEW, "profiles");
    vec![g]
}

fn dns_cache(v: &Value) -> Vec<ReportGroup> {
    // resolvectl statistics cannot enumerate records. Its INFO entries carry
    // OS statistics, whereas Windows A/AAAA/CNAME/etc. entries are records.
    let (statistics, mut entries): (Vec<_>, Vec<_>) = items(v)
        .iter()
        .partition(|entry| text(entry, "record_type").as_deref() == Some("INFO"));
    let mut output = Vec::new();
    if !statistics.is_empty() {
        let mut g = empty_group("DNS cache statistics");
        for statistic in statistics.iter().take(PREVIEW) {
            let data = name(statistic, "data", "Statistic value unavailable");
            if let Some((label, value)) = data
                .split_once(':')
                .filter(|(label, _)| !label.trim().is_empty())
            {
                row(
                    &mut g,
                    label.trim(),
                    if value.trim().is_empty() {
                        "Unavailable"
                    } else {
                        value.trim()
                    },
                );
            } else {
                row(&mut g, name(statistic, "name", "OS statistic"), data);
            }
        }
        row(
            &mut g,
            "Scope",
            if entries.is_empty() {
                "OS-reported statistics; individual cached DNS records were not enumerated."
            } else {
                "OS-reported statistics; individual cached DNS records are listed separately."
            },
        );
        omitted(&mut g, statistics.len(), PREVIEW, "cache statistics");
        output.push(g);
    }
    if entries.is_empty() && !output.is_empty() {
        return output;
    }
    entries.sort_by_key(|e| {
        (
            name(e, "name", ""),
            name(e, "record_type", ""),
            name(e, "data", ""),
        )
    });
    let mut g = inventory(
        "Cached DNS records",
        entries.len(),
        if entries.len() == 1 {
            "record"
        } else {
            "records"
        },
    );
    summarize_counts(
        &mut g,
        "Record types",
        &named_counts(entries.iter().copied(), "record_type", "Unknown"),
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "name", "Name unavailable"),
            combine([
                text(e, "record_type"),
                text(e, "data"),
                count(e, "ttl").map(|n| format!("TTL {n} s")),
            ]),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "cached records");
    output.push(g);
    output
}

fn ipv6(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group("IPv6 connectivity");
    row(
        &mut g,
        "Reach",
        match text(v, "connectivity").as_deref() {
            Some("Full") => "IPv6 connectivity probe succeeded",
            Some("LinkLocal") => "Link-local addresses only; no global IPv6",
            Some("None") => "No successful IPv6 connectivity recorded",
            _ => "Unknown",
        },
    );
    row(
        &mut g,
        "HTTPS over IPv6",
        match flag(v, "v6_http_ok") {
            Some(true) => "Succeeded",
            Some(false) => "Failed",
            None => "Not measured",
        },
    );
    unit(&mut g, v, "v4_connect_ms", "IPv4 TCP connect", "ms");
    unit(&mut g, v, "v6_connect_ms", "IPv6 TCP connect", "ms");
    unit(&mut g, v, "v6_penalty_ms", "IPv6 minus IPv4", "ms");
    let mut addresses = list(v, "addresses").iter().collect::<Vec<_>>();
    addresses.sort_by_key(|e| (name(e, "scope", "") != "global", name(e, "interface", "")));
    row(
        &mut g,
        "Addresses",
        format!("{} collected", addresses.len()),
    );
    for e in addresses.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "interface", "Unknown interface"),
            combine([text(e, "address"), text(e, "scope")]),
        );
    }
    omitted(&mut g, addresses.len(), PREVIEW, "IPv6 addresses");
    vec![g]
}

fn mtu(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        (
            name(e, "interface", "")
                .to_ascii_lowercase()
                .contains("loopback"),
            count(e, "mtu").unwrap_or(u64::MAX),
            name(e, "interface", ""),
        )
    });
    let mut g = inventory("Interface MTU", entries.len(), "interfaces");
    row(
        &mut g,
        "Meaning",
        "Configured interface limit; path limit is measured separately.",
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "interface", "Unknown interface"),
            count(e, "mtu")
                .filter(|n| *n > 0)
                .map(|n| format!("{n} bytes"))
                .unwrap_or_else(|| "Unavailable".to_string()),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "interfaces");
    vec![g]
}

fn states(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group(
        if v.get("scope").and_then(Value::as_str) == Some("process_visible_endpoints") {
            "TCP endpoints visible to this user"
        } else {
            "TCP state snapshot"
        },
    );
    for (key, label) in [
        ("established", "Connected"),
        ("listen", "Listening"),
        ("syn_sent", "Connecting (SYN sent)"),
        ("syn_received", "Incoming handshake"),
        ("close_wait", "App must close"),
        ("time_wait", "Recent closes"),
    ] {
        tally(&mut g, v, key, label);
    }
    let closing_counts = ["fin_wait_1", "fin_wait_2", "closing", "last_ack"]
        .iter()
        .filter_map(|k| count(v, k))
        .collect::<Vec<_>>();
    if !closing_counts.is_empty() {
        row(
            &mut g,
            "Other closing states",
            closing_counts.iter().sum::<u64>().to_string(),
        );
    }
    if g.rows.is_empty() {
        row(&mut g, "Availability", "TCP state counters unavailable");
    }
    vec![g]
}

fn reverse_dns(v: &Value) -> Vec<ReportGroup> {
    let entries = items(v);
    let mut g = inventory("Reverse DNS", entries.len(), "addresses checked");
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "label", "Address"),
            format!(
                "{} → {}",
                name(e, "ip", "Unknown IP"),
                name(e, "hostname", "No hostname returned")
            ),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "addresses");
    vec![g]
}

fn tls(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group("TLS inspection evidence");
    // `detected: false` also represents inconclusive checks.
    row(
        &mut g,
        "Finding",
        name(v, "description", "TLS inspection assessment unavailable"),
    );
    let tests = list(v, "tests");
    for e in tests.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "host", "Unknown host"),
            text(e, "actual_issuer")
                .map(|s| format!("Observed issuer: {s}"))
                .unwrap_or_else(|| "Certificate issuer unavailable".to_string()),
        );
    }
    omitted(&mut g, tests.len(), PREVIEW, "TLS tests");
    vec![g]
}

fn traffic(v: &Value) -> Vec<ReportGroup> {
    let mut entries = items(v).iter().collect::<Vec<_>>();
    entries.sort_by_key(|e| {
        (
            std::cmp::Reverse(total_traffic(e)),
            name(e, "interface", ""),
        )
    });
    let mut g = inventory("Traffic totals", entries.len(), "interfaces");
    row(
        &mut g,
        "Scope",
        "Cumulative OS byte counters, not current throughput.",
    );
    for e in entries.iter().take(PREVIEW) {
        row(
            &mut g,
            name(e, "interface", "Unknown interface"),
            combine([
                count(e, "rx_bytes").map(|n| format!("{} received", bytes(n))),
                count(e, "tx_bytes").map(|n| format!("{} sent", bytes(n))),
            ]),
        );
    }
    omitted(&mut g, entries.len(), PREVIEW, "interfaces");
    vec![g]
}

fn wifi(v: &Value) -> Vec<ReportGroup> {
    let entries = items(v);
    let mut output = vec![inventory("Wi-Fi links", entries.len(), "radio links")];
    omitted(&mut output[0], entries.len(), ENTITIES, "Wi-Fi links");
    for e in entries.iter().take(ENTITIES) {
        let mut g = assessment(e, &name(e, "interface", "Wi-Fi interface"));
        field(&mut g, e, "ssid", "Network");
        row(
            &mut g,
            "Signal",
            combine([
                fmt_unit(e, "rssi_dbm", "dBm"),
                fmt_unit(e, "signal_pct", "%"),
                fmt_unit(e, "noise_dbm", "dBm").map(|n| format!("noise floor {n}")),
                fmt_unit(e, "snr_db", "dB").map(|n| format!("signal-to-noise {n}")),
            ]),
        );
        row(
            &mut g,
            "Radio",
            combine([
                text(e, "band"),
                count(e, "channel").map(|n| format!("channel {n}")),
                text(e, "phy_mode"),
            ]),
        );
        row(
            &mut g,
            "Negotiated rate",
            combine([
                fmt_unit(e, "rx_rate_mbps", "Mbps").map(|s| format!("receive {s}")),
                fmt_unit(e, "tx_rate_mbps", "Mbps").map(|s| format!("transmit {s}")),
            ]),
        );
        field(&mut g, e, "security", "Security");
        field(&mut g, e, "bssid", "Access point");
        output.push(g);
    }
    output
}

fn dns_benchmark(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "DNS performance and integrity");
    field(&mut g, v, "fastest", "Fastest measured");
    unit(
        &mut g,
        v,
        "system_vs_fastest_ms",
        "System minus fastest",
        "ms",
    );
    row(
        &mut g,
        "NXDOMAIN rewrite",
        match flag(v, "hijack_detected") {
            Some(true) => "Detected",
            Some(false) => "Not observed in test",
            None => "Unknown / not measured",
        },
    );
    row(
        &mut g,
        "DNSSEC validation",
        match flag(v, "dnssec_validating") {
            Some(true) => "Bogus zone rejected; valid control resolved",
            Some(false) => "Bogus signed zone resolved",
            None => "Unknown / inconclusive",
        },
    );
    let mut resolvers = list(v, "resolvers").iter().collect::<Vec<_>>();
    resolvers.sort_by(|a, b| {
        num(a, "avg_ms")
            .unwrap_or(f64::MAX)
            .total_cmp(&num(b, "avg_ms").unwrap_or(f64::MAX))
    });
    for e in resolvers.iter().take(PREVIEW) {
        row(
            &mut g,
            format!(
                "{} ({})",
                name(e, "name", "Resolver"),
                name(e, "server", "Unknown server")
            ),
            format!(
                "{} · {}/{} queries succeeded",
                fmt_unit(e, "avg_ms", "ms average")
                    .unwrap_or_else(|| "Timing unavailable".to_string()),
                count(e, "queries_ok")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string()),
                count(e, "queries_total")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string())
            ),
        );
    }
    omitted(&mut g, resolvers.len(), PREVIEW, "resolvers");
    vec![g]
}

fn portal(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "Network sign-in check");
    tally(&mut g, v, "http_status", "HTTP status");
    field(&mut g, v, "redirect_location", "Redirect");
    // The assessment distinguishes an inconclusive HTTP failure from a clear
    // response; a false portal boolean alone cannot make that distinction.
    if count(v, "http_status") == Some(200) {
        row(
            &mut g,
            "Expected response",
            match flag(v, "body_matched") {
                Some(true) => "Matched",
                Some(false) => "Altered or unexpected",
                None => "Unknown",
            },
        );
    }
    vec![g]
}

fn clock(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "Clock synchronization");
    if let Some(offset) = num(v, "offset_ms") {
        row(
            &mut g,
            "Local clock",
            if offset == 0.0 {
                "No measured offset".to_string()
            } else {
                format!(
                    "{} ms {}",
                    decimal(offset.abs()),
                    if offset > 0.0 { "ahead" } else { "behind" }
                )
            },
        );
    } else {
        row(&mut g, "Local clock", "Offset unavailable");
    }
    row(
        &mut g,
        "Source",
        match text(v, "source").as_deref() {
            Some("sntp") => "SNTP (UDP/123)",
            Some("http-date") => "HTTP Date fallback (about 1 s precision)",
            _ => "Unknown",
        },
    );
    tally(&mut g, v, "servers_responded", "SNTP responders");
    if flag(v, "ntp_blocked") == Some(true) {
        row(
            &mut g,
            "SNTP reachability",
            "No server replied; filtering or unreachability is possible.",
        );
    }
    vec![g]
}

fn route_path(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "Route path");
    field(&mut g, v, "target", "Destination");
    row(
        &mut g,
        "Trace result",
        match flag(v, "reached") {
            Some(true) => "Destination reached",
            Some(false) => "Destination not reached by this trace",
            None => "Unknown",
        },
    );
    unit(&mut g, v, "first_hop_ms", "First hop", "ms");
    tally(&mut g, v, "isp_boundary_hop", "First public hop");
    if let Some(jump) = v.get("largest_jump").filter(|j| !j.is_null()) {
        row(
            &mut g,
            "Largest RTT jump",
            format!(
                "{} · hops {} → {} · {}",
                fmt_unit(jump, "delta_ms", "ms").unwrap_or_else(|| "Unknown".to_string()),
                count(jump, "from_hop")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string()),
                count(jump, "to_hop")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string()),
                name(jump, "segment", "segment unknown")
            ),
        );
    }
    let hops = list(v, "hops");
    row(
        &mut g,
        "Hop responses",
        format!(
            "{} of {} hop records include an address; silent hops do not prove packet loss.",
            hops.iter().filter(|h| text(h, "ip").is_some()).count(),
            hops.len()
        ),
    );
    // Include the first and final hops; prioritize the largest jump endpoints
    // over arbitrary middle rows when the trace is long.
    let jump_from = v.get("largest_jump").and_then(|j| count(j, "from_hop"));
    let jump_to = v.get("largest_jump").and_then(|j| count(j, "to_hop"));
    let boundary = count(v, "isp_boundary_hop");
    let mut selected = hops.iter().enumerate().collect::<Vec<_>>();
    selected.sort_by_key(|(i, h)| {
        (
            if *i == 0 || *i + 1 == hops.len() {
                0
            } else if [jump_from, jump_to, boundary].contains(&count(h, "number")) {
                1
            } else {
                2
            },
            *i,
        )
    });
    selected.truncate(PREVIEW);
    selected.sort_by_key(|(i, _)| *i);
    for (_, h) in &selected {
        row(
            &mut g,
            format!(
                "Hop {}",
                count(h, "number")
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "?".to_string())
            ),
            combine([
                Some(name(h, "ip", "No address response")),
                fmt_unit(h, "avg_ms", "ms average"),
                (flag(h, "timed_out") == Some(true)).then(|| "Probe timeout".to_string()),
            ]),
        );
    }
    omitted(&mut g, hops.len(), selected.len(), "hop records");
    vec![g]
}

fn ping_evidence(v: &Value, key: &str) -> String {
    match text(v, key).as_deref() {
        Some("complete") => "Complete probe".to_string(),
        Some("incomplete") => "Incomplete probe; loss unavailable".to_string(),
        Some("timed_out") => "Probe timed out; loss unavailable".to_string(),
        Some("tool_unavailable") => "Ping utility unavailable".to_string(),
        Some("unparseable") => "Unrecognized ping output; loss unavailable".to_string(),
        Some("execution_failed") => "Ping could not run; loss unavailable".to_string(),
        _ => "Probe evidence unavailable".to_string(),
    }
}

fn packet_loss(v: &Value) -> Vec<ReportGroup> {
    let entries = items(v);
    let mut output = vec![inventory("Sustained ping probes", entries.len(), "targets")];
    row(
        &mut output[0],
        "Interpretation",
        "Compare targets: one host may deprioritize ping replies.",
    );
    omitted(&mut output[0], entries.len(), ENTITIES, "targets");
    for e in entries.iter().take(ENTITIES) {
        let mut g = assessment(
            e,
            &format!(
                "{} ({})",
                name(e, "label", "Target"),
                name(e, "host", "Unknown host")
            ),
        );
        row(&mut g, "Probe", ping_evidence(e, "probe_evidence"));
        row(
            &mut g,
            "Packet loss",
            if text(e, "probe_evidence").as_deref() == Some("complete") {
                fmt_unit(e, "loss_pct", "%").unwrap_or_else(|| "Unavailable".to_string())
            } else {
                "Unavailable (packet accounting incomplete)".to_string()
            },
        );
        if let (Some(sent), Some(received)) = (count(e, "sent"), count(e, "received")) {
            row(
                &mut g,
                "Utility counts",
                format!("{received}/{sent} replies/sent"),
            );
        } else {
            tally(&mut g, e, "echo_replies_observed", "Echo replies observed");
        }
        row(
            &mut g,
            "Reply latency",
            combine([
                fmt_unit(e, "avg_ms", "ms average"),
                fmt_unit(e, "p95_ms", "ms P95"),
                fmt_unit(e, "jitter_ms", "ms jitter"),
            ]),
        );
        output.push(g);
    }
    output
}

fn path_mtu(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "Path MTU discovery");
    field(&mut g, v, "target", "Destination");
    row(
        &mut g,
        "Largest passing MTU",
        count(v, "path_mtu")
            .filter(|n| *n > 0)
            .map(|n| format!("{n} bytes"))
            .unwrap_or_else(|| {
                "Unavailable; don't-fragment probes did not establish a limit".to_string()
            }),
    );
    tally(&mut g, v, "probes", "Probes used");
    vec![g]
}

fn nat(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "NAT topology inference");
    for (key, label) in [
        ("gateway_ip", "Gateway"),
        ("hop2_ip", "Second hop"),
        ("public_ip", "Public address"),
    ] {
        field(&mut g, v, key, label);
    }
    if flag(v, "double_nat_suspected") == Some(true) {
        row(&mut g, "Double NAT", "Suspected from two private subnets");
    }
    if flag(v, "cgnat_detected") == Some(true) {
        row(
            &mut g,
            "Carrier-grade NAT",
            "100.64.0.0/10 address observed",
        );
    }
    if let Some(n) = count(v, "nat_layers_estimate") {
        row(
            &mut g,
            "Estimated layers",
            format!("{n} inferred; hidden hops/NAT may be unobservable"),
        );
    }
    vec![g]
}

fn arp_health(v: &Value) -> Vec<ReportGroup> {
    let mut g = assessment(v, "Neighbor table health");
    field(&mut g, v, "gateway_mac", "Gateway MAC");
    if flag(v, "gateway_in_table") == Some(true) {
        row(&mut g, "Gateway entry", "Present in the collected table");
    }
    let duplicates = list(v, "duplicate_ip_macs");
    row(&mut g, "Multiple-MAC IPs", duplicates.len().to_string());
    for e in duplicates.iter().take(PREVIEW) {
        let macs = list(e, "macs");
        let mut summary = macs
            .iter()
            .take(3)
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ");
        if macs.len() > 3 {
            summary.push_str(&format!(
                "; {} more MACs in raw view or --json",
                macs.len() - 3
            ));
        }
        row(&mut g, name(e, "ip", "Unknown IP"), summary);
    }
    omitted(&mut g, duplicates.len(), PREVIEW, "duplicate IPs");
    vec![g]
}

fn load_evidence(v: &Value, key: &str) -> String {
    match text(v, key).as_deref() {
        Some("measured") => "Measured with transfer overlap",
        Some("skipped_fast") => "Not measured (--fast)",
        Some("byte_budget") => "Not measured (speed byte limit)",
        Some("baseline_unavailable") => "Not measured (idle baseline unavailable)",
        Some("no_verified_transfer") => "No successful transfer overlap observed",
        Some("insufficient_samples") => "Too few samples with transfer overlap",
        Some("timed_out") => "Timed out before enough loaded samples",
        _ => "Measurement evidence unavailable",
    }
    .to_string()
}

fn bufferbloat(v: &Value) -> Vec<ReportGroup> {
    let mut g = empty_group("Responsiveness under load");
    row(
        &mut g,
        "Finding",
        name(v, "description", "No bufferbloat assessment available"),
    );
    row(
        &mut g,
        "Coverage",
        name(v, "measurement", "Unavailable").replace('_', " "),
    );
    unit(&mut g, v, "unloaded_latency_ms", "Idle ping RTT", "ms");
    if text(v, "measurement").as_deref() == Some("complete") {
        field(&mut g, v, "grade", "Overall grade");
    }
    let mut output = vec![g];
    for (title, evidence, latency, delta, grade, samples) in [
        (
            "During download",
            "download_evidence",
            "loaded_latency_ms",
            "download_bloat_ms",
            "download_grade",
            "samples_download",
        ),
        (
            "During upload",
            "upload_evidence",
            "upload_loaded_latency_ms",
            "upload_bloat_ms",
            "upload_grade",
            "samples_upload",
        ),
    ] {
        let mut phase = empty_group(title);
        row(&mut phase, "Evidence", load_evidence(v, evidence));
        if text(v, evidence).as_deref() == Some("measured") {
            unit(&mut phase, v, latency, "Loaded ping RTT", "ms");
            unit(&mut phase, v, delta, "Added latency", "ms");
            field(&mut phase, v, grade, "Grade");
            tally(&mut phase, v, samples, "Qualified samples");
        }
        output.push(phase);
    }
    output
}

fn median(values: &[Value]) -> Option<f64> {
    let mut values = values
        .iter()
        .filter_map(Value::as_f64)
        .filter(|v| v.is_finite())
        .collect::<Vec<_>>();
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.is_empty() {
        None
    } else if values.len().is_multiple_of(2) {
        Some((values[middle - 1] + values[middle]) / 2.0)
    } else {
        Some(values[middle])
    }
}

fn warnings(g: &mut ReportGroup, values: &[Value]) {
    for warning in values.iter().take(3).filter_map(Value::as_str) {
        row(g, "Caution", warning);
    }
    omitted(g, values.len(), 3, "warnings");
}

fn speed(v: &Value) -> Vec<ReportGroup> {
    let mut output = Vec::new();
    if let Some(measurement) = v.get("measurement").filter(|m| m.is_object()) {
        for (key, title) in [
            ("download", "Sustained download"),
            ("upload", "Sustained upload"),
        ] {
            let direction = &measurement[key];
            let mut g = empty_group(title);
            // The zero-valued compatibility aliases cannot represent missing
            // measurements. The nullable estimates are authoritative.
            row(
                &mut g,
                "Throughput",
                fmt_unit(direction, "sustainedMbps", "Mbps")
                    .unwrap_or_else(|| "Unavailable".to_string()),
            );
            row(
                &mut g,
                "Qualification",
                match text(direction, "qualification").as_deref() {
                    Some("measured") => "Measured sustained throughput".to_string(),
                    Some("provisional") if direction.get("contributors").is_some() => {
                        "Provisional. At least one disputed rate was not verified.".to_string()
                    }
                    Some("provisional") => {
                        "Provisional; short window or unconfirmed receiver accounting".to_string()
                    }
                    Some("unavailable") | None => "No valid sustained estimate".to_string(),
                    Some(other) => other.replace(['_', '-'], " "),
                },
            );
            if direction.get("contributors").is_some() {
                for c in list(direction, "contributors") {
                    if let (Some(mbps), Some(weight)) = (num(c, "mbps"), num(c, "weight")) {
                        let source = name(c, "network", "Network");
                        let rule = if c.get("medianOf").is_some() {
                            " · median of three"
                        } else {
                            ""
                        };
                        row(
                            &mut g,
                            &source,
                            format!("{mbps:.2} Mbps · {:.1}%{rule}", weight * 100.),
                        );
                    }
                }
                let label = match num(direction, "ceilingMbps") {
                    Some(speed) => format!(
                        "{speed:.2} Mbps via {}",
                        name(&direction["fastest"], "network", "unknown")
                    ),
                    None => "Unconfirmed. Two passes must agree within 10% on one route.".into(),
                };
                row(&mut g, "Fastest repeatable", label);
            } else {
                unit(
                    &mut g,
                    direction,
                    "ceilingMbps",
                    "Repeatable ceiling",
                    "Mbps",
                );
            }
            if let Some(ms) = num(direction, "measuredMs").filter(|ms| *ms > 0.0) {
                row(
                    &mut g,
                    "Measured window",
                    format!(
                        "{} s · {} intervals",
                        decimal(ms / 1000.0),
                        count(direction, "samples")
                            .map(|n| n.to_string())
                            .unwrap_or_else(|| "unknown".to_string())
                    ),
                );
            }
            if let Some(range) = direction.get("repeatability").filter(|r| !r.is_null()) {
                if let (Some(lower), Some(upper)) = (num(range, "lower"), num(range, "upper")) {
                    row(
                        &mut g,
                        "Observed repeat range",
                        format!("{}–{} Mbps", decimal(lower), decimal(upper)),
                    );
                }
            }
            if let Some(providers) = measurement
                .get("primaryProviders")
                .and_then(|p| p.get(key))
                .and_then(Value::as_array)
            {
                row(
                    &mut g,
                    "Primary networks",
                    providers
                        .iter()
                        .filter_map(Value::as_str)
                        .map(|s| match s {
                            "cloudflare" => "Cloudflare",
                            "msak" => "M-Lab MSAK",
                            other => other,
                        })
                        .take(PREVIEW)
                        .collect::<Vec<_>>()
                        .join(", "),
                );
                omitted(&mut g, providers.len(), PREVIEW, "primary networks");
            }
            warnings(&mut g, list(direction, "warnings"));
            output.push(g);
        }
        let mut g = empty_group("Test scope");
        row(
            &mut g,
            "Method",
            format!(
                "v{} · {} profile",
                name(v, "methodology_version", "5"),
                match text(v, "provider_set").as_deref() {
                    Some("full") => "Deep",
                    Some("fast") => "Quick",
                    _ => "Selected",
                }
            ),
        );
        row(
            &mut g,
            "Completion",
            match text(measurement, "stopReason").as_deref() {
                Some("complete") => "Completed the selected plan".to_string(),
                Some("byte-limit") => "Stopped at the transfer byte limit".to_string(),
                Some("time-limit") => "Stopped at the test time limit".to_string(),
                Some("network-change") => "Stopped because the network path changed".to_string(),
                Some("cancelled") => "Cancelled; measurements may be partial".to_string(),
                Some(other) => other.replace(['_', '-'], " "),
                None => "Completion reason unavailable".to_string(),
            },
        );
        if let Some(ms) = num(measurement, "elapsedMs") {
            row(&mut g, "Elapsed", format!("{} s", decimal(ms / 1000.0)));
        }
        if let Some(n) = count(measurement, "bytesTransferred") {
            row(&mut g, "Transferred", bytes(n));
        }
        if let Some(n) = count(measurement, "byteLimit") {
            row(&mut g, "Byte limit", bytes(n));
        }
        warnings(&mut g, list(v, "warnings"));
        output.push(g);
    } else {
        let mut g = empty_group("Speed measurement");
        row(
            &mut g,
            "Method",
            format!(
                "Legacy v{} result",
                name(v, "methodology_version", "unknown")
            ),
        );
        for (key, label) in [("download_mbps", "Download"), ("upload_mbps", "Upload")] {
            row(
                &mut g,
                label,
                num(v, key)
                    .filter(|n| *n > 0.0)
                    .map(|n| format!("{} Mbps", decimal(n)))
                    .unwrap_or_else(|| "Unavailable".to_string()),
            );
        }
        unit(&mut g, v, "duration_s", "Elapsed", "s");
        warnings(&mut g, list(v, "warnings"));
        output.push(g);
    }
    if let Some(latency) = v.pointer("/measurement/latency").filter(|l| l.is_object()) {
        let mut g = empty_group("HTTP round-trip latency");
        for (key, label) in [("ping", "Idle ping"), ("jitter", "Jitter (P95 minus P50)")] {
            row(
                &mut g,
                label,
                fmt_unit(latency, key, "ms").unwrap_or_else(|| "Unavailable".into()),
            );
        }
        for (key, label) in [("download", "During download"), ("upload", "During upload")] {
            let loaded = &latency[key];
            let value = match (num(loaded, "ms"), num(loaded, "delta")) {
                (Some(ms), Some(change)) => format!("{ms:.2} ms · {change:+.2} ms vs matched idle"),
                _ => "Unavailable".into(),
            };
            row(&mut g, label, value);
        }
        row(
            &mut g,
            "HTTP failures",
            format!(
                "{} of {} requests · packet loss unknown",
                count(latency, "failures").unwrap_or_default(),
                count(latency, "attempts").unwrap_or_default()
            ),
        );
        output.push(g);
    } else if let Some(latency) = v.get("http_latency").filter(|l| l.is_object()) {
        let mut g = empty_group("HTTP round-trip latency");
        for (key, label) in [
            ("idle", "Idle median"),
            ("download", "During download"),
            ("upload", "During upload"),
        ] {
            let samples = list(latency, key);
            let failures = latency
                .get("failures")
                .and_then(|f| count(f, key))
                .unwrap_or(0);
            row(
                &mut g,
                label,
                median(samples)
                    .map(|n| {
                        format!(
                            "{} ms · {} replies · {failures} failed probes",
                            decimal(n),
                            samples.len()
                        )
                    })
                    .unwrap_or_else(|| format!("Unavailable · {failures} failed probes")),
            );
        }
        row(
            &mut g,
            "Meaning",
            "HTTP timing, separate from ICMP ping and server TCP RTT.",
        );
        output.push(g);
    } else if let Some(ms) = num(v, "ping_ms") {
        let mut g = empty_group("Idle latency");
        row(&mut g, "Reported RTT", format!("{} ms", decimal(ms)));
        unit(&mut g, v, "jitter_ms", "Jitter (P95 minus P50)", "ms");
        output.push(g);
    }
    let providers = list(v, "providers");
    if !providers.is_empty() {
        let mut g = inventory("Provider observations", providers.len(), "providers");
        for p in providers.iter().take(PREVIEW) {
            row(
                &mut g,
                name(p, "provider", "Provider name unavailable"),
                combine([
                    fmt_unit(p, "download_mbps", "Mbps down"),
                    fmt_unit(p, "upload_mbps", "Mbps up"),
                    text(p, "availability"),
                    text(p, "error"),
                    text(p, "provider")
                        .filter(|s| s.contains("NDT7"))
                        .map(|_| "Single stream; separate from headline".to_string()),
                ]),
            );
        }
        omitted(&mut g, providers.len(), PREVIEW, "provider observations");
        output.push(g);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rendered(key: &str, value: Value) -> String {
        groups(key, &value)
            .into_iter()
            .map(|g| {
                format!(
                    "{}\n{}",
                    g.title,
                    g.rows
                        .into_iter()
                        .map(|(k, v)| format!("{k}: {v}"))
                        .collect::<Vec<_>>()
                        .join("\n")
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn every_deep_collector_has_a_human_summary() {
        for key in crate::diagnostics::live::TECH_KEYS {
            let value = if matches!(
                *key,
                "arp_table"
                    | "routing_table"
                    | "active_connections"
                    | "listening_ports"
                    | "dhcp_info"
                    | "adapter_hw_stats"
                    | "vpn_info"
                    | "dns_cache"
                    | "mtu_info"
                    | "reverse_dns"
                    | "traffic_counters"
                    | "wifi"
                    | "packet_loss"
            ) {
                json!([])
            } else {
                json!({})
            };
            let result = rendered(key, value);
            assert!(!result.is_empty(), "Missing summary for {key}");
            assert!(
                !result.contains("Entry 1"),
                "Raw inventory leaked into {key}"
            );
        }
    }

    #[test]
    fn inventories_are_ranked_named_and_bounded() {
        let entries = (0..100).map(|n| json!({"interface":format!("en{n}"),"rx_bytes":n*1024,"tx_bytes":1024,"rx_formatted":"compatibility mirror"})).collect::<Vec<_>>();
        let result = rendered("traffic_counters", json!(entries));
        assert!(result.contains("en99: 99 KiB received"));
        assert!(result.contains("95 more interfaces"));
        assert!(!result.contains("en0:"));
        assert!(!result.contains("compatibility mirror"));
        assert!(result.lines().count() < 12);
        let routes = rendered(
            "routing_table",
            json!([{"destination":"10.1.0.0","gateway":"On-link","interface":"en0","metric":1},{"destination":"0.0.0.0","mask":"0.0.0.0","gateway":"10.1.0.1","interface":"en0","metric":100}]),
        );
        assert!(routes.find("Default: via 10.1.0.1").unwrap() < routes.find("10.1.0.0:").unwrap());
    }

    #[test]
    fn unavailable_or_partial_probes_never_become_measured_loss() {
        let result = rendered(
            "packet_loss",
            json!([{"label":"Cloudflare","host":"1.1.1.1","probe_evidence":"timed_out","sent":null,"received":null,"echo_replies_observed":2,"loss_pct":0,"avg_ms":10,"assessment":"Probe timed out; loss unavailable"}]),
        );
        assert!(result.contains("Cloudflare (1.1.1.1)"));
        assert!(result.contains("Packet loss: Unavailable"));
        assert!(result.contains("Echo replies observed: 2"));
        assert!(!result.contains("0 %"));
        let result = rendered(
            "bufferbloat",
            json!({"measurement":"partial","description":"Upload did not establish load","grade":"A","unloaded_latency_ms":12,"download_evidence":"measured","loaded_latency_ms":20,"download_bloat_ms":8,"download_grade":"A","upload_evidence":"no_verified_transfer","upload_loaded_latency_ms":0,"upload_grade":"A"}),
        );
        assert!(result.contains("Added latency: 8 ms"));
        assert!(result.contains("No successful transfer overlap"));
        assert!(!result.contains("Overall grade"));
        assert!(!result.contains("Loaded ping RTT: 0 ms"));
    }

    #[test]
    fn false_defaults_and_unknown_results_remain_unknown() {
        let tls = rendered(
            "tls_inspection",
            json!({"detected":false,"description":"TLS inspection check inconclusive: timeout","tests":[{"host":"cloudflare.com","intercepted":false,"actual_issuer":null}]}),
        );
        assert!(tls.contains("inconclusive"));
        assert!(tls.contains("issuer unavailable"));
        assert!(!tls.contains("clear"));
        let mtu = rendered(
            "path_mtu",
            json!({"path_mtu":0,"clamped":true,"target":"1.1.1.1","assessment":"DF probes filtered"}),
        );
        assert!(mtu.contains("Largest passing MTU: Unavailable"));
        assert!(!mtu.contains("0 bytes"));
        let firewall = rendered(
            "firewall_info",
            json!({"enabled":false,"profiles":[],"summary":"Could not determine firewall status"}),
        );
        assert!(!firewall.contains("Disabled"));
        let dns = rendered(
            "dns_benchmark",
            json!({"assessment":"Checks inconclusive","hijack_detected":null,"dnssec_validating":null,"resolvers":[]}),
        );
        assert!(dns.contains("DNSSEC validation: Unknown / inconclusive"));
    }

    #[test]
    fn disputed_rates_and_matched_delays_survive_the_technician_view() {
        let result = rendered(
            "speed",
            json!({
                "methodology_version":"6.2","provider_set":"fast",
                "measurement":{
                    "download":{"sustainedMbps":59.54,"qualification":"provisional","contributors":[
                        {"network":"Cloudflare","mbps":1.68,"weight":0.5},
                        {"network":"M-Lab","mbps":117.39,"weight":0.5,"medianOf":[3.4,117.39,138.89]}
                    ]},
                    "upload":{"sustainedMbps":50.48,"qualification":"provisional","contributors":[],
                        "ceilingMbps":105.59,"fastest":{"network":"M-Lab"}},
                    "latency":{"ping":117.15,"jitter":100.77,"download":{"ms":246.9,"delta":129.75},"failures":2,"attempts":115}
                },
                "http_latency":{"idle":[9999]}
            }),
        );
        assert!(result.contains("Provisional"));
        assert!(result.contains("117.39 Mbps · 50.0% · median of three"));
        assert!(result.contains("Unconfirmed"));
        assert!(result.contains("105.59 Mbps via M-Lab"));
        assert!(result.contains("+129.75 ms vs matched idle"));
        assert!(result.contains("2 of 115 requests"));
        assert!(!result.contains("9999"));
    }

    #[test]
    fn v5_uses_case_sensitive_estimates_without_legacy_mirrors() {
        let result = rendered(
            "speed",
            json!({"methodology_version":"5.0","provider_set":"fast","download_mbps":9999,"upload_mbps":0,"capacity":{"download":9999},"measurement":{"download":{"sustainedMbps":125.5,"ceilingMbps":130,"measuredMs":5000,"samples":20,"qualification":"measured","warnings":[]},"upload":{"sustainedMbps":null,"measuredMs":0,"samples":0,"qualification":"unavailable","warnings":["Upload lacks receiver confirmation"]},"primaryProviders":{"download":["cloudflare"],"upload":[]},"bytesTransferred":1048576,"byteLimit":2097152,"elapsedMs":12300,"stopReason":"byte-limit","traces":[{"points":[{"bytes":99999}]}]},"http_latency":{"idle":[10,12,14],"download":[25,35],"upload":[],"failures":{"upload":2}},"providers":[{"provider":"M-Lab NDT7","download_mbps":75,"availability":"ran"}]}),
        );
        assert!(result.contains("Throughput: 125.5 Mbps"));
        assert!(result.contains("Throughput: Unavailable"));
        assert!(result.contains("Measured window: 5 s · 20 intervals"));
        assert!(result.contains("Idle median: 12 ms"));
        assert!(result.contains("During download: 30 ms"));
        assert!(result.contains("Single stream; separate from headline"));
        assert!(result.contains("Completion: Stopped at the transfer byte limit"));
        assert!(!result.contains("9999"));
        assert!(!result.contains("points"));
    }

    #[test]
    fn wifi_dns_and_clock_have_units_and_named_entities() {
        let wifi = rendered(
            "wifi",
            json!([{"interface":"en0","ssid":"Studio","rssi_dbm":-61,"noise_dbm":-91,"snr_db":30,"signal_pct":80,"channel":36,"band":"5 GHz","phy_mode":"802.11ax","rx_rate_mbps":600,"tx_rate_mbps":480,"assessment":"Good signal"}]),
        );
        assert!(wifi.contains("Studio"));
        assert!(wifi.contains("-61 dBm"));
        assert!(wifi.contains("noise floor -91 dBm"));
        assert!(wifi.contains("signal-to-noise 30 dB"));
        assert!(wifi.contains("transmit 480 Mbps"));
        let dns = rendered(
            "dns_benchmark",
            json!({"assessment":"System resolver is slow","resolvers":[{"name":"System","server":"system","avg_ms":45,"queries_ok":3,"queries_total":3},{"name":"Quad9","server":"9.9.9.9","avg_ms":12,"queries_ok":2,"queries_total":3}]}),
        );
        assert!(dns.contains("Quad9 (9.9.9.9): 12 ms average · 2/3 queries succeeded"));
        let clock = rendered(
            "clock_sync",
            json!({"offset_ms":-1500,"source":"http-date","servers_responded":0,"ntp_blocked":true,"assessment":"NTP unreachable"}),
        );
        assert!(clock.contains("1500 ms behind"));
        assert!(clock.contains("about 1 s precision"));
    }

    #[test]
    fn dns_cache_os_statistics_are_not_counted_as_cached_records() {
        use crate::diagnostics::dns_cache::DnsCacheEntry;

        let statistic = DnsCacheEntry {
            name: "Cache Statistics".to_string(),
            record_type: "INFO".to_string(),
            data: "Current Cache Size: 32".to_string(),
            ttl: None,
        };
        let statistics_only = serde_json::to_value([statistic.clone()]).unwrap();
        let summary = groups("dns_cache", &statistics_only);
        assert_eq!(summary.len(), 1);
        assert_eq!(summary[0].title, "DNS cache statistics");
        assert!(summary[0]
            .rows
            .contains(&("Current Cache Size".to_string(), "32".to_string())));
        let rendered = rendered("dns_cache", statistics_only);
        assert!(rendered.contains("individual cached DNS records were not enumerated"));
        assert!(!rendered.contains("Collected: 1 records"));
        assert!(!rendered.contains("INFO"));

        let record = DnsCacheEntry {
            name: "example.com".to_string(),
            record_type: "A".to_string(),
            data: "192.0.2.1".to_string(),
            ttl: Some(120),
        };
        let mixed = groups(
            "dns_cache",
            &serde_json::to_value([statistic, record]).unwrap(),
        );
        assert_eq!(mixed.len(), 2);
        assert_eq!(mixed[1].title, "Cached DNS records");
        assert!(mixed[1]
            .rows
            .contains(&("Collected".to_string(), "1 record".to_string())));
        assert!(mixed[1].rows.contains(&(
            "example.com".to_string(),
            "A · 192.0.2.1 · TTL 120 s".to_string()
        )));
        assert!(!mixed[1]
            .rows
            .iter()
            .any(|(_, value)| value.contains("INFO")));
    }

    #[test]
    fn serialized_collectors_use_actual_names_and_honest_scope() {
        use crate::diagnostics::{
            adapter_hw_stats::AdapterHwStat, dhcp::DhcpLease, listening_ports::ListeningPort,
        };
        let lease = DhcpLease {
            interface: "en0".to_string(),
            dhcp_enabled: true,
            dhcp_server: Some("192.168.1.1".to_string()),
            lease_obtained: None,
            lease_expires: Some("86400s lease duration".to_string()),
            ip_address: Some("192.168.1.20".to_string()),
            subnet_mask: Some("255.255.255.0".to_string()),
            default_gateway: Some("192.168.1.1".to_string()),
        };
        let lease = rendered("dhcp_info", serde_json::to_value([lease]).unwrap());
        assert!(lease.contains("DHCP server: 192.168.1.1"));
        assert!(lease.contains("Lease timing: 86400s lease duration"));
        assert!(!lease.contains("Expires"));
        let listener = ListeningPort {
            protocol: "TCP".to_string(),
            address: "0.0.0.0".to_string(),
            port: 22,
            pid: Some(52),
            process_name: Some("sshd".to_string()),
        };
        let listener = rendered("listening_ports", serde_json::to_value([listener]).unwrap());
        assert!(listener.contains("TCP 22: 0.0.0.0 · sshd (PID 52)"));
        assert!(listener.contains("firewall reachability not tested"));
        let hardware = AdapterHwStat {
            name: "Ethernet".to_string(),
            rx_bytes: 2048,
            tx_bytes: 1024,
            rx_packets: 4,
            tx_packets: 2,
            rx_errors: 0,
            tx_errors: 1,
            link_speed: Some("1 Gbps".to_string()),
            duplex: Some("Full".to_string()),
        };
        let hardware = rendered(
            "adapter_hw_stats",
            serde_json::to_value([hardware]).unwrap(),
        );
        assert!(hardware.contains("Cumulative OS counters"));
        assert!(hardware.contains("Received: 2 KiB"));
        assert!(hardware.contains("Errors: 0 receive · 1 transmit"));
    }

    #[test]
    fn collected_names_cannot_inject_terminal_controls_or_rows() {
        let values = json!([{"interface":"en0\n\u{001b}[31m\u{202e}","ssid":"Studio\r\nNetwork","assessment":"Good\u{001b}[0m","security":"x".repeat(1000)}]);
        let output = groups("wifi", &values);
        for g in output {
            for s in std::iter::once(g.title).chain(g.rows.into_iter().flat_map(|(k, v)| [k, v])) {
                assert!(!s.chars().any(char::is_control));
                assert!(!s.contains('\u{202e}'));
                assert!(s.chars().count() < 300);
            }
        }
    }
}
