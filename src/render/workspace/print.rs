//! Compact scrollback export of the same overview and named measurements as the TUI.
use std::io::IsTerminal;

use ratatui::text::Span;

use super::{sanitize, wrap_text, Reading, ReadingKind, Section, Workspace};
use crate::{config::Config, diagnostics::DiagnosticResults, reading_help};

pub(crate) fn render(results: &DiagnosticResults, config: &Config) -> String {
    let width = if std::io::stdout().is_terminal() {
        crossterm::terminal::size()
            .map(|(cols, _)| usize::from(cols))
            .unwrap_or(100)
    } else {
        100
    };
    render_at_width(results, config, width)
}

fn render_at_width(results: &DiagnosticResults, config: &Config, width: usize) -> String {
    let width = width.max(1);
    let unicode = config.use_unicode;
    let mut workspace = Workspace::new();
    workspace.finish(results);
    let mut out = String::new();
    let title = config
        .title
        .as_deref()
        .unwrap_or("ND-300 technician report");
    line(&mut out, title, width, unicode);
    line(&mut out, &results.timestamp, width, unicode);
    for reading in workspace.overview() {
        match reading.kind {
            ReadingKind::Heading => {
                out.push('\n');
                line(&mut out, &reading.value.to_uppercase(), width, unicode);
            }
            ReadingKind::Summary => line(&mut out, &reading.value, width, unicode),
            ReadingKind::Row => row(&mut out, &reading.label, &reading.value, width, unicode),
        }
    }

    // Keep long inventories behind the interactive section and verbose export.
    // Preview representative measurements across groups. Inventory counts and
    // explanatory boilerplate must not displace the observations themselves.
    for topic in [
        "connection",
        "routing",
        "ping",
        "dns",
        "ports",
        "speed",
        "services",
    ] {
        let mut first = true;
        for section in workspace.sections.iter().filter(|s| {
            (!s.core || matches!(s.key, "dns" | "latency" | "ports" | "speed"))
                && s.key != "overview"
                && reading_help::for_section(s.key).topic == topic
        }) {
            let previews = preview(section);
            if previews.is_empty() {
                continue;
            }
            if first {
                out.push('\n');
                line(
                    &mut out,
                    &format!("{} DETAILS", topic.to_uppercase()),
                    width,
                    unicode,
                );
                first = false;
            }
            for (index, preview) in previews.iter().enumerate() {
                row(
                    &mut out,
                    if index == 0 { &section.title } else { "" },
                    preview,
                    width,
                    unicode,
                );
            }
        }
    }
    out.push('\n');
    line(
        &mut out,
        "Expanded report: nd300 -t --plain --verbose",
        width,
        unicode,
    );
    line(&mut out, "Reading guides: nd300 explain", width, unicode);
    out
}

fn preview(section: &Section) -> Vec<String> {
    if section.interrupted {
        return vec!["Interrupted by a network path change".to_owned()];
    }
    if section.deadline {
        return vec!["Incomplete at the scan deadline".to_owned()];
    }
    if section.value.is_null() {
        return Vec::new();
    }
    let mut groups: Vec<(&str, Vec<&Reading>)> = Vec::new();
    for reading in &section.readings {
        match reading.kind {
            ReadingKind::Heading => groups.push((&reading.value, Vec::new())),
            ReadingKind::Row => {
                if let Some((_, rows)) = groups.last_mut() {
                    rows.push(reading);
                }
            }
            ReadingKind::Summary => {}
        }
    }
    let mut output = Vec::new();
    for (title, rows) in &groups {
        let mut candidates: Vec<_> = rows
            .iter()
            .enumerate()
            .filter(|(_, row)| !bookkeeping(row))
            .collect();
        candidates.sort_by_key(|(index, row)| (priority(section.key, &row.label), *index));
        candidates.truncate(4);
        candidates.sort_by_key(|(index, _)| *index);
        if candidates.is_empty() {
            continue;
        }
        let values = candidates
            .into_iter()
            .map(|(_, row)| row.text())
            .collect::<Vec<_>>()
            .join(" / ");
        let cumulative = matches!(
            section.key,
            "protocol_stats" | "adapter_hw_stats" | "traffic_counters"
        );
        let suffix = if cumulative { " (cumulative)" } else { "" };
        let value = if title.eq_ignore_ascii_case(&section.title) {
            format!("{values}{suffix}")
        } else {
            format!("{title}{suffix} - {values}")
        };
        let importance = if section.key == "speed" {
            match *title {
                "Test scope" => 2,
                "Provider observations" => 1,
                _ => 0,
            }
        } else {
            0
        };
        output.push((importance, value));
    }
    output.sort_by_key(|(importance, _)| *importance);
    let remaining = output.len().saturating_sub(3);
    let mut output = output
        .into_iter()
        .take(3)
        .map(|(_, value)| value)
        .collect::<Vec<_>>();
    if remaining > 0 {
        output.push(format!(
            "+{remaining} more detail {} in the expanded report",
            if remaining == 1 { "group" } else { "groups" }
        ));
    }
    // An empty inventory is itself a useful observation. Use its accounting
    // only when there are no named entities or measured readings to preview.
    if output.is_empty() {
        if let Some((_, row)) = groups
            .iter()
            .flat_map(|(title, rows)| rows.iter().map(move |row| (*title, row)))
            .find(|(_, row)| row.label == "Collected")
        {
            output.push(format!("Recorded inventory: {}", row.value));
        }
    }
    output
}

fn bookkeeping(row: &Reading) -> bool {
    if row.label == "Addresses" {
        return row.value.ends_with(" collected");
    }
    matches!(
        row.label.as_str(),
        "Collected"
            | "More"
            | "Scope"
            | "Meaning"
            | "Interpretation"
            | "Types"
            | "States"
            | "Processes"
            | "Record types"
            | "Default routes"
            | "Coverage"
    )
}

fn priority(key: &str, label: &str) -> u8 {
    if key == "protocol_stats" {
        return match label {
            "Retransmitted segments"
            | "Failed connections"
            | "Reset connections"
            | "Receive errors"
            | "No-port errors"
            | "Received errors"
            | "Sent errors" => 0,
            _ => 1,
        };
    }
    match label {
        "Network"
        | "Signal"
        | "Radio"
        | "Negotiated rate"
        | "Reply latency"
        | "Packet loss"
        | "Idle ping RTT"
        | "Loaded ping RTT"
        | "Added latency"
        | "Local clock"
        | "Source"
        | "IPv4 TCP connect"
        | "IPv6 TCP connect"
        | "IPv6 minus IPv4"
        | "Largest passing MTU"
        | "Throughput"
        | "Repeatable ceiling"
        | "Observed repeat range"
        | "Idle median"
        | "During download"
        | "During upload"
        | "System minus fastest"
        | "Errors"
        | "Double NAT"
        | "Carrier-grade NAT" => 0,
        "Evidence" | "Probe" | "Method" | "Configuration" | "Reported status"
        | "NXDOMAIN rewrite" | "DNSSEC validation" => 2,
        "Utility counts"
        | "Echo replies observed"
        | "Qualified samples"
        | "SNTP responders"
        | "Measured window"
        | "Primary networks"
        | "Hop responses"
        | "Probes used" => 3,
        _ => 1,
    }
}

fn display_text(text: &str, unicode: bool) -> String {
    let text = sanitize(text);
    if unicode {
        return text;
    }
    let mut output = String::with_capacity(text.len());
    for ch in text.chars() {
        output.push_str(match ch {
            '·' | '•' | '∙' => "/",
            '–' | '—' | '‑' | '−' => "-",
            '→' => "->",
            '←' => "<-",
            '↔' => "<->",
            '↑' => "up",
            '↓' => "down",
            '…' => "...",
            '‘' | '’' => "'",
            '“' | '”' => "\"",
            '≤' => "<=",
            '≥' => ">=",
            '×' => "x",
            '±' => "+/-",
            '✓' => "[OK]",
            '⚠' => "[!]",
            '✗' => "[FAIL]",
            _ => {
                output.push(ch);
                continue;
            }
        });
    }
    output
}

fn line(out: &mut String, text: &str, width: usize, unicode: bool) {
    for (line, _) in wrap_text(&display_text(text, unicode), width) {
        out.push_str(line.trim_end());
        out.push('\n');
    }
}

fn row(out: &mut String, label: &str, value: &str, width: usize, unicode: bool) {
    let label = display_text(label, unicode);
    let value = display_text(value, unicode);
    let label_width = Span::raw(&label).width();
    let column = 22;
    if width < 54 || label_width + 2 > column {
        let text = if label.is_empty() {
            value
        } else {
            format!("{label}: {value}")
        };
        line(out, &text, width, unicode);
        return;
    }
    for (index, (part, _)) in wrap_text(&value, width - column).into_iter().enumerate() {
        if index == 0 {
            out.push_str(&label);
            out.push_str(&" ".repeat(column - label_width));
        } else {
            out.push_str(&" ".repeat(column));
        }
        out.push_str(part.trim_end());
        out.push('\n');
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::{DiagnosticResult, TechnicianResults};
    use serde_json::{json, Value};

    fn section_preview(key: &'static str, value: Value) -> String {
        let mut section = Section::new(key, crate::diagnostics::live::CORE_KEYS.contains(&key));
        section.set(None, value);
        preview(&section).join("\n")
    }

    fn results() -> DiagnosticResults {
        DiagnosticResults {
            timestamp: "2026-12-01T12:00:00Z".into(),
            adapters: DiagnosticResult::ok("Adapters", "Connected"),
            interfaces: DiagnosticResult::ok("Network", "Connected"),
            gateway: DiagnosticResult::ok("Gateway", "Reachable"),
            dns: DiagnosticResult::ok("DNS", "Resolved"),
            public_ip: DiagnosticResult::ok("Internet", "Connected"),
            latency: DiagnosticResult::ok("Latency", "Healthy"),
            speed: DiagnosticResult::skip("Speed", "Not measured (--fast)"),
            ports: DiagnosticResult::ok("Ports", "Connected"),
            interface_details: None,
            adapter_details: None,
            gateway_details: None,
            dns_details: None,
            public_ip_details: None,
            latency_details: None,
            speed_details: None,
            port_details: None,
            technician: Some(TechnicianResults::default()),
            timed_out: false,
        }
    }

    #[test]
    fn narrow_plain_text_preserves_addresses_without_ellipses() {
        let mut text = String::new();
        let address = "2001:db8:1200:1234:5678:aabb:ccdd:eeff";
        row(&mut text, "IPv6", address, 20, true);
        assert!(text.replace('\n', "").contains(address));
        assert!(text.lines().all(|line| Span::raw(line).width() <= 20));
    }

    #[test]
    fn previews_skip_inventory_chatter_and_reach_named_measurements() {
        for (key, value, expected) in [
            (
                "arp_table",
                json!([{"ip":"192.0.2.1","mac":"02:00:00:00:00:01","interface":"en0","entry_type":"dynamic"}]),
                "192.0.2.1: 02:00:00:00:00:01",
            ),
            (
                "routing_table",
                json!([{"destination":"0.0.0.0","gateway":"192.0.2.1","interface":"en0","metric":12}]),
                "Default: via 192.0.2.1",
            ),
            (
                "active_connections",
                json!([{"process_name":"Browser","pid":7,"protocol":"TCP","local_addr":"192.0.2.2:50000","remote_addr":"203.0.113.5:443","state":"ESTABLISHED"}]),
                "Browser (PID 7): TCP 192.0.2.2:50000",
            ),
            (
                "listening_ports",
                json!([{"process_name":"Service","pid":8,"protocol":"TCP","port":8080,"address":"127.0.0.1"}]),
                "TCP 8080: 127.0.0.1",
            ),
            (
                "dhcp_info",
                json!([{"interface":"Ethernet","dhcp_enabled":true,"ip_address":"192.0.2.2","default_gateway":"192.0.2.1"}]),
                "Address: 192.0.2.2",
            ),
            (
                "protocol_stats",
                json!({"tcp":{"current_connections":4,"failed_connections":2,"segments_retransmitted":3},"udp":{"receive_errors":1}}),
                "Retransmitted segments: 3",
            ),
            (
                "adapter_hw_stats",
                json!([{"name":"Ethernet","rx_bytes":2048,"tx_bytes":1024,"rx_errors":2,"tx_errors":0,"link_speed":"1 Gbps","duplex":"Full"}]),
                "Errors: 2 receive",
            ),
            (
                "vpn_info",
                json!([{"name":"Test tunnel","status":"up","ip_address":"192.0.2.9"}]),
                "Test tunnel: up",
            ),
            (
                "dns_cache",
                json!([{"name":"example.test","record_type":"A","data":"192.0.2.5","ttl":30}]),
                "example.test: A",
            ),
            (
                "mtu_info",
                json!([{"interface":"Ethernet","mtu":1500}]),
                "Ethernet: 1500 bytes",
            ),
            (
                "reverse_dns",
                json!([{"label":"Gateway","ip":"192.0.2.1","hostname":"router.test"}]),
                "192.0.2.1 → router.test",
            ),
            (
                "traffic_counters",
                json!([{"interface":"Ethernet","rx_bytes":2048,"tx_bytes":1024}]),
                "Ethernet: 2 KiB received",
            ),
            (
                "wifi",
                json!([{"interface":"wlan0","ssid":"Test network","rssi_dbm":-51,"band":"5 GHz","channel":36,"tx_rate_mbps":1200,"assessment":"Healthy signal"}]),
                "Signal: -51 dBm",
            ),
            (
                "packet_loss",
                json!([{"label":"Test host","host":"192.0.2.1","probe_evidence":"complete","sent":10,"received":9,"loss_pct":10,"avg_ms":12,"assessment":"Some replies missing"}]),
                "Packet loss: 10 %",
            ),
        ] {
            let output = section_preview(key, value);
            assert!(output.contains(expected), "{key} lost {expected}: {output}");
            assert!(!output.contains("Collected:"), "{key}: {output}");
            assert!(!output.contains("Full data:"), "{key}: {output}");
        }
    }

    #[test]
    fn previews_include_both_bufferbloat_phases_with_measurement_evidence() {
        let output = section_preview(
            "bufferbloat",
            json!({"description":"Download increased latency","measurement":"complete","unloaded_latency_ms":12,"grade":"C","download_evidence":"measured","loaded_latency_ms":64,"download_bloat_ms":52,"download_grade":"C","samples_download":8,"upload_evidence":"measured","upload_loaded_latency_ms":24,"upload_bloat_ms":12,"upload_grade":"A","samples_upload":8}),
        );
        assert!(output.contains("Idle ping RTT: 12 ms"));
        assert!(output.contains(
            "During download - Evidence: Measured with transfer overlap / Loaded ping RTT: 64 ms"
        ));
        assert!(output.contains("Added latency: 52 ms"));
        assert!(output.contains(
            "During upload - Evidence: Measured with transfer overlap / Loaded ping RTT: 24 ms"
        ));
        assert!(output.contains("Added latency: 12 ms"));
        assert!(!output.contains("Coverage:"));
    }

    #[test]
    fn dns_cache_statistics_remain_visible_without_an_inventory_count() {
        let output = section_preview(
            "dns_cache",
            json!([{"name":"Cache Statistics","record_type":"INFO","data":"Current Cache Size: 32","ttl":0}]),
        );
        assert!(output.contains("Current Cache Size: 32"), "{output}");
        assert!(!output.contains("Collected:"));
    }

    #[test]
    fn dns_resolver_addresses_are_data_rather_than_address_inventory_counts() {
        let output = section_preview(
            "dns",
            json!({"servers":[{"address":"192.0.2.53","reachable":true}],"resolution_tests":[{"domain":"example.test","resolved":true,"resolution_time_ms":7,"resolved_ips":["192.0.2.5"]}]}),
        );
        assert!(output.contains("Addresses: 192.0.2.53"));
        assert!(output.contains("example.test: Resolved · 7 ms lookup"));
    }

    #[test]
    fn cumulative_counters_keep_their_scope_when_boilerplate_is_removed() {
        let output = section_preview(
            "traffic_counters",
            json!([{"interface":"en0","rx_bytes":2048,"tx_bytes":1024}]),
        );
        assert!(output.contains("Traffic totals (cumulative)"));
        assert!(!output.contains("Scope:"));
    }

    #[test]
    fn large_entity_previews_are_bounded_with_an_explicit_remainder() {
        let value = (0..4).map(|n| json!({"interface":format!("en{n}"),"dhcp_enabled":true,"ip_address":format!("192.0.2.{}",n+1)})).collect::<Vec<_>>();
        let output = section_preview("dhcp_info", json!(value));
        assert!(output.contains("en0 -"));
        assert!(output.contains("en2 -"));
        assert!(!output.contains("en3 -"));
        assert!(output.contains("+1 more detail group in the expanded report"));
        assert_eq!(output.lines().count(), 4);
    }

    #[test]
    fn partial_probe_preview_does_not_promote_requested_counts_or_stale_zero_loss() {
        let output = section_preview(
            "packet_loss",
            json!([{"label":"Test host","host":"192.0.2.1","probe_evidence":"timed_out","sent":null,"received":null,"echo_replies_observed":2,"loss_pct":0,"avg_ms":10,"assessment":"Timed out; loss unavailable"}]),
        );
        assert!(output.contains("Packet loss: Unavailable"));
        assert!(output.contains("Reply latency: 10 ms average"));
        assert!(!output.contains("Packet loss: 0"));
    }

    #[test]
    fn ascii_output_transliterates_ui_punctuation_before_wrapping() {
        let mut output = String::new();
        row(
            &mut output,
            "Route",
            "192.0.2.1 → 203.0.113.5 · 8–12 ms …",
            54,
            false,
        );
        assert!(output.is_ascii());
        assert!(output.contains("->"));
        let value = output
            .lines()
            .flat_map(|line| line.get(22..).unwrap_or_default().split_whitespace())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(value.contains("8-12 ms ..."), "{output}");
        assert!(output.lines().all(|line| Span::raw(line).width() <= 54));
        let ascii = render_at_width(&results(), &Config::default().with_ascii(), 54);
        assert!(ascii.is_ascii(), "{ascii}");
        let unicode = display_text("Café · 8–12 ms → host", true);
        assert_eq!(unicode, "Café · 8–12 ms → host");
        assert_eq!(
            display_text("Café · 8–12 ms → host", false),
            "Café / 8-12 ms -> host"
        );
    }

    #[test]
    fn interrupted_and_deadline_previews_do_not_reuse_stale_measurements() {
        let mut section = Section::new("traffic_counters", false);
        section.set(None, json!([{"interface":"en0","rx_bytes":2048}]));
        section.deadline = true;
        assert_eq!(preview(&section), ["Incomplete at the scan deadline"]);
        section.interrupted = true;
        assert_eq!(preview(&section), ["Interrupted by a network path change"]);
    }
}
