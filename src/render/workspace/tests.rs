use super::*;
use ratatui::{backend::TestBackend, Terminal};

fn key(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

fn render(state: &mut Workspace, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| draw(frame, state, &Config::default()))
        .unwrap();
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect()
}

#[test]
fn layout_adapts_to_portrait_medium_wide_and_wide_short() {
    assert_eq!(layout_mode(Rect::new(0, 0, 70, 30)), LayoutMode::Narrow);
    assert_eq!(layout_mode(Rect::new(0, 0, 90, 120)), LayoutMode::Narrow);
    assert_eq!(layout_mode(Rect::new(0, 0, 90, 60)), LayoutMode::Narrow);
    assert_eq!(layout_mode(Rect::new(0, 0, 100, 30)), LayoutMode::Medium);
    assert_eq!(layout_mode(Rect::new(0, 0, 80, 25)), LayoutMode::Medium);
    assert_eq!(layout_mode(Rect::new(0, 0, 180, 45)), LayoutMode::Wide);
    assert_eq!(layout_mode(Rect::new(0, 0, 180, 10)), LayoutMode::Wide);
    let mut state = Workspace::new();
    for (width, height) in [(1, 1), (10, 3), (35, 80), (100, 30), (180, 45), (180, 8)] {
        render(&mut state, width, height);
        state.focus = Focus::Readings;
        render(&mut state, width, height);
        state.help = true;
        render(&mut state, width, height);
        state.help = false;
    }
}

#[test]
fn narrow_enter_and_escape_preserve_the_selected_section() {
    let mut state = Workspace::new();
    state.key(key(KeyCode::Down));
    let selected = state.selected;
    assert!(render(&mut state, 55, 25).contains("Sections"));
    state.key(key(KeyCode::Enter));
    assert_eq!(state.focus, Focus::Readings);
    assert!(render(&mut state, 55, 25).contains("Collecting"));
    assert_eq!(state.key(key(KeyCode::Esc)), Intent::None);
    assert_eq!(state.focus, Focus::Sections);
    assert_eq!(state.selected, selected);
    assert_eq!(state.key(key(KeyCode::Char('q'))), Intent::Quit);
}

#[test]
fn every_advertised_collector_is_present_and_updates_in_place() {
    let mut state = Workspace::new();
    assert_eq!(state.sections.len(), 1 + CORE_KEYS.len() + TECH_KEYS.len());
    state.selected = 2;
    state.positions.insert(
        state.sections[2].key,
        Position {
            reading: 4,
            offset: 30,
        },
    );
    let key = state.sections[2].key;
    state.update(SectionEvent {
        key,
        status: Some(DiagnosticResult::warn("check", "warning")),
        value: serde_json::json!({"interface": "Ethernet"}),
    });
    assert_eq!(state.selected, 2);
    assert_eq!(
        state.positions[key],
        Position {
            reading: 4,
            offset: 30
        }
    );
    assert_eq!(state.sections[2].marker(), "WARN");
}

#[test]
fn wrapping_preserves_long_values_and_resize_anchors() {
    let value = format!("{} / IPv6 fe80::abcd:ef00:1234:5678", "x".repeat(320));
    let readings = vec![Reading::new("SSID", &value), Reading::new("Second", "end")];
    let lines = wrap_readings(&readings, 23, "");
    let joined: String = lines
        .iter()
        .filter(|line| line.position.reading == 0)
        .map(|line| line.text.as_str())
        .collect();
    assert_eq!(joined, readings[0].text());
    assert!(lines
        .iter()
        .all(|line| Line::from(line.text.as_str()).width() <= 23));
    let anchor = lines[8].position;
    let wider = wrap_readings(&readings, 37, "");
    let index = line_at(&wider, anchor);
    assert_eq!(wider[index].position.reading, anchor.reading);
    assert!(wider[index].position.offset <= anchor.offset);
    assert!(anchor.offset - wider[index].position.offset < 37);
}

#[test]
fn search_finds_reading_values_and_escape_clears_without_quitting() {
    let mut state = Workspace::new();
    let section_key = TECH_KEYS[0];
    state.update(SectionEvent {
        key: section_key,
        status: None,
        value: serde_json::json!({"remote_address":"203.0.113.44", "name":"test"}),
    });
    state.key(key(KeyCode::Char('/')));
    for ch in "203.0.113.44".chars() {
        state.key(key(KeyCode::Char(ch)));
    }
    state.key(key(KeyCode::Enter));
    assert_eq!(state.visible().len(), 2);
    assert_eq!(state.sections[state.selected].key, TECH_KEYS[0]);
    assert_eq!(state.key(key(KeyCode::Esc)), Intent::None);
    assert!(state.query.is_empty());
    state.key(key(KeyCode::Char('/')));
    assert_eq!(
        state.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
        Intent::Interrupt
    );
}

#[test]
fn overview_leads_with_issues_then_connection_performance_and_reachability() {
    let mut state = Workspace::new();
    state.update(SectionEvent {
        key: "adapters",
        status: Some(DiagnosticResult::ok("Adapter", "Healthy")),
        value: Value::Null,
    });
    state.update(SectionEvent {
        key: "dns",
        status: Some(DiagnosticResult::fail("DNS", "Resolution failed")),
        value: Value::Null,
    });
    state.update(SectionEvent {
        key: TECH_KEYS[0],
        status: None,
        value: serde_json::json!([{ "state": "observation" }]),
    });
    let readings = state.overview();
    let fail = readings
        .iter()
        .position(|r| r.value == "Resolution failed")
        .unwrap();
    let okay = readings.iter().position(|r| r.value == "Healthy").unwrap();
    assert!(fail < okay);
    let headings: Vec<_> = readings
        .iter()
        .filter(|r| r.kind == ReadingKind::Heading)
        .map(|r| r.value.as_str())
        .collect();
    assert_eq!(
        headings,
        [
            "Needs attention",
            "Connection",
            "Performance",
            "Reachability",
            "Scan coverage"
        ]
    );
    assert!(!readings
        .iter()
        .any(|r| r.value.contains("readings available")));
    assert!(readings.iter().any(|r| r.label == "In progress"));
}

#[test]
fn terminal_control_sequences_are_visible_text() {
    let clean = sanitize("ssid\x1b[2J\r\u{009b}31m\u{202e}evil\nnext\tend");
    assert!(!clean.contains('\x1b'));
    assert!(!clean.contains('\r'));
    assert!(!clean.contains('\u{009b}'));
    assert!(!clean.contains('\u{202e}'));
    assert!(clean.contains("\\u{1b}[2J"));
    assert!(clean.contains('\n'));
}

fn final_results() -> DiagnosticResults {
    DiagnosticResults {
        timestamp: "test".into(),
        adapters: DiagnosticResult::ok("Adapters", "Authoritative result"),
        interfaces: DiagnosticResult::ok("Interfaces", "Ready"),
        gateway: DiagnosticResult::ok("Gateway", "Ready"),
        dns: DiagnosticResult::ok("DNS", "Ready"),
        public_ip: DiagnosticResult::ok("Public IP", "Ready"),
        latency: DiagnosticResult::ok("Latency", "Ready"),
        speed: DiagnosticResult::skip("Speed", "Skipped"),
        ports: DiagnosticResult::ok("Ports", "Ready"),
        interface_details: None,
        adapter_details: None,
        gateway_details: None,
        dns_details: None,
        public_ip_details: None,
        latency_details: None,
        speed_details: None,
        port_details: None,
        technician: Some(crate::diagnostics::TechnicianResults::default()),
        timed_out: false,
    }
}

#[test]
fn final_snapshot_is_authoritative_and_partial_checks_are_distinct() {
    let mut state = Workspace::new();
    let mut results = final_results();
    results
        .technician
        .as_mut()
        .unwrap()
        .unfinished_checks
        .push("route_path");
    results
        .technician
        .as_mut()
        .unwrap()
        .interrupted_checks
        .push("bufferbloat");
    results.technician.as_mut().unwrap().topology_timestamp = "2026-12-01T12:00:00Z".into();
    results.timed_out = true;
    state.finish(&results);
    state.update(SectionEvent {
        key: "adapters",
        status: Some(DiagnosticResult::fail("Old event", "Stale result")),
        value: Value::Null,
    });
    assert_eq!(
        state.sections[1].status.as_ref().unwrap().summary,
        "Authoritative result"
    );
    assert!(state.complete && state.partial);
    assert_eq!(
        state
            .sections
            .iter()
            .find(|s| s.key == "route_path")
            .unwrap()
            .marker(),
        "TIME"
    );
    assert_eq!(
        state
            .sections
            .iter()
            .find(|s| s.key == "bufferbloat")
            .unwrap()
            .marker(),
        "PATH"
    );
    assert_eq!(
        state
            .sections
            .iter()
            .find(|s| s.key == "arp_table")
            .unwrap()
            .marker(),
        "N/A"
    );
    let output = render(&mut state, 180, 30);
    assert!(output.contains("PARTIAL"));
    assert!(!output.contains("COMPLETE"));
    assert!(output.contains("Topology observed"));
}

#[test]
fn unicode_graphemes_and_whitespace_survive_wrapping() {
    let original = "accent e\u{301} / 👩‍💻 / 日本語  spaced  value";
    let lines = wrap_text(original, 10);
    assert_eq!(
        lines.iter().map(|(s, _)| s.as_str()).collect::<String>(),
        original
    );
    assert!(lines
        .iter()
        .all(|(s, _)| Line::from(s.as_str()).width() <= 10));
    assert!(lines.iter().any(|(s, _)| s.contains("👩‍💻")));
    assert!(lines.iter().any(|(s, _)| s.contains("e\u{301}")));
}

#[test]
fn ascii_panes_use_ascii_borders_and_large_collections_reach_the_end() {
    let mut state = Workspace::new();
    let mut terminal = Terminal::new(TestBackend::new(180, 12)).unwrap();
    terminal
        .draw(|frame| {
            draw(
                frame,
                &mut state,
                &Config::default().with_ascii().with_colors(false),
            )
        })
        .unwrap();
    let content: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(!content.contains('─'));
    assert!(!content.contains('│'));
    assert!(content.contains('+'));
    state.selected = CORE_KEYS.len() + 1;
    let section_key = state.sections[state.selected].key;
    state.update(SectionEvent { key: section_key, status: None, value: Value::Array((0..10_000).map(|index| serde_json::json!({"entry":index,"address": format!("203.0.113.{}", index % 255)})).collect()) });
    state.focus = Focus::Readings;
    state.key(key(KeyCode::Char('r')));
    render(&mut state, 80, 25);
    state.key(key(KeyCode::End));
    assert!(render(&mut state, 80, 25).contains("9999"));
    let anchor = state.raw_positions[section_key];
    render(&mut state, 100, 40);
    state.key(key(KeyCode::Up));
    assert_ne!(state.raw_positions[section_key], anchor);
}

#[test]
fn grouped_layout_reflows_preserves_values_and_exposes_both_columns() {
    let readings = vec![
        Reading::heading("Connection"),
        Reading::new("Address", "2001:db8:abcd:1234:5678:90ab:cdef:1234"),
        Reading::new(
            "Interface",
            "Ethernet with a complete descriptive adapter name",
        ),
        Reading::heading("Performance"),
        Reading::new("Latency", "14.7 ms"),
        Reading::new("Loss", "0.0% across 30 measured replies"),
    ];
    let wide = wrap_readings(&readings, 120, "14.7");
    assert!(wide.iter().any(|line| line.right.is_some()));
    let latency_row = line_at(
        &wide,
        Position {
            reading: 4,
            offset: 0,
        },
    );
    assert!(wide[latency_row]
        .right
        .as_ref()
        .is_some_and(|line| line.text.contains("14.7") && line.matched));
    let narrow = wrap_readings(&readings, 28, "");
    assert!(narrow.iter().all(|line| line.right.is_none()));
    let address: String = narrow
        .iter()
        .filter(|line| line.position.reading == 1)
        .map(|line| line.text.as_str())
        .collect();
    assert!(address.contains("2001:db8:abcd:1234:5678:90ab:cdef:1234"));
    assert!(narrow
        .iter()
        .all(|line| Line::from(line.text.as_str()).width() <= 28));
}

#[test]
fn raw_evidence_is_opt_in_at_every_size_and_keeps_its_own_scroll() {
    let mut state = Workspace::new();
    state.update(SectionEvent {
        key: "gateway", status: Some(DiagnosticResult::ok("Gateway", "Responding")),
        value: serde_json::json!({"ip":"192.0.2.1", "reachable":true, "latency_ms":2.4, "packets_requested":3, "packets_sent":3, "packets_received":3, "probe_evidence":"complete", "implementation_record":"raw-only-detail"}),
    });
    state.selected = state
        .sections
        .iter()
        .position(|s| s.key == "gateway")
        .unwrap();
    state.focus = Focus::Readings;
    for width in [42, 80, 180] {
        let grouped = render(&mut state, width, 30);
        assert!(grouped.contains("192.0.2.1"));
        assert!(!grouped.contains("raw-only-detail"));
        state.key(key(KeyCode::Char('r')));
        assert!(state.raw);
        assert!(render(&mut state, width, 30).contains("raw evidence"));
        state.key(key(KeyCode::End));
        assert!(render(&mut state, width, 30).contains("raw-only-detail"));
        state.key(key(KeyCode::Char('r')));
        assert!(!state.raw);
    }
}

#[test]
fn shortcuts_follow_available_evidence_and_completion() {
    let mut state = Workspace::new();
    assert!(!state.shortcuts(140).contains("r raw"));
    assert!(!state.shortcuts(140).contains("p print"));
    state.key(key(KeyCode::Char('R')));
    assert!(state.notice.contains("Select a measurement"));
    state.key(key(KeyCode::Down));
    assert!(!state.shortcuts(80).contains("r raw"));
    let section = state.sections[state.selected].key;
    state.update(SectionEvent {
        key: section,
        status: None,
        value: Value::Null,
    });
    assert!(!state.shortcuts(80).contains("r raw"));
    state.update(SectionEvent {
        key: section,
        status: None,
        value: serde_json::json!({"sample": 7}),
    });
    assert!(state.shortcuts(42).contains("r raw"));
    state.key(key(KeyCode::Char('R')));
    assert!(state.showing_raw());
    assert!(state.shortcuts(42).contains("r grouped"));
    state.key(key(KeyCode::Char('r')));
    assert!(!state.showing_raw());
    state.complete = true;
    for width in [42, 80, 140] {
        let hints = state.shortcuts(width);
        assert!(hints.contains("p print to terminal"));
        assert!(hints.len() <= width as usize);
    }
    assert_eq!(state.key(key(KeyCode::Char('P'))), Intent::Print);
    assert_eq!(state.key(key(KeyCode::Char('p'))), Intent::Print);
}

#[test]
fn contextual_guide_scrolls_and_returns_to_the_same_reading() {
    let mut state = Workspace::new();
    state.selected = state.sections.iter().position(|s| s.key == "dns").unwrap();
    state.focus = Focus::Readings;
    state.positions.insert(
        "dns",
        Position {
            reading: 3,
            offset: 12,
        },
    );
    let anchor = state.positions["dns"];
    state.key(key(KeyCode::Char('i')));
    assert!(state.guide);
    let first = render(&mut state, 44, 12);
    assert!(first.contains("Esc back / Guide"));
    state.key(key(KeyCode::End));
    let last = render(&mut state, 44, 12);
    assert_ne!(first, last);
    assert_eq!(state.key(key(KeyCode::Esc)), Intent::None);
    assert!(!state.guide);
    assert_eq!(state.sections[state.selected].key, "dns");
    assert_eq!(state.positions["dns"], anchor);
    assert_eq!(state.focus, Focus::Readings);
    state.selected = 0;
    state.key(key(KeyCode::Char('i')));
    assert!(render(&mut state, 80, 25).contains("Reading the report"));
}

#[test]
fn narrow_guides_keep_the_return_control_visible_before_long_topic_titles() {
    let mut state = Workspace::new();
    state.selected = state
        .sections
        .iter()
        .position(|s| s.key == "dns_benchmark")
        .unwrap();
    state.key(key(KeyCode::Char('i')));
    for (width, height) in [(45, 80), (28, 12), (12, 8)] {
        let screen = render(&mut state, width, height);
        assert!(
            screen.contains("Esc back"),
            "return hint missing at {width}x{height}"
        );
    }
    let screen = render(&mut state, 45, 80);
    assert!(screen.contains("DNS resolution, cache and validation"));
    state.key(key(KeyCode::Esc));
    assert!(!state.guide);
    assert_eq!(state.sections[state.selected].key, "dns_benchmark");
}

#[test]
fn overview_snapshot_reports_measurements_and_missing_evidence_honestly() {
    let mut state = Workspace::new();
    state.update(SectionEvent { key: "gateway", status: Some(DiagnosticResult::ok("Gateway", "Healthy")), value: serde_json::json!({"ip":"192.0.2.1","latency_ms":2.4,"reachable":true,"packets_received":3,"packets_sent":3}) });
    state.update(SectionEvent { key: "speed", status: Some(DiagnosticResult::ok("Speed", "Measured")), value: serde_json::json!({"measurement":{"download":{"sustainedMbps":419.8},"upload":{"sustainedMbps":null}},"download_mbps":419.8,"upload_mbps":0.0}) });
    state.update(SectionEvent {
        key: "packet_loss",
        status: None,
        value: serde_json::json!([{"label":"Cloudflare","loss_pct":null}]),
    });
    let snapshot = state.overview();
    assert!(snapshot
        .iter()
        .any(|r| r.label == "Gateway" && r.value.contains("192.0.2.1")));
    assert!(snapshot
        .iter()
        .any(|r| r.label == "Throughput" && r.value == "Down 419.8 Mbps / Up unavailable"));
    assert!(snapshot
        .iter()
        .any(|r| r.label == "Sustained loss" && r.value.contains("measurement unavailable")));
    assert!(!snapshot
        .iter()
        .any(|r| r.label == "Sustained loss" && r.value.contains("0.0%")));
}

#[test]
fn deep_assessments_surface_in_overview_and_navigation_without_core_verdicts() {
    let mut state = Workspace::new();
    for (section_key, value) in [
        (
            "dns_benchmark",
            serde_json::json!({"level":"fail","assessment":"DNS hijack detected: non-existent domains resolve","hijack_detected":true}),
        ),
        (
            "wifi",
            serde_json::json!([
                {"interface":"wlan0","level":"ok","assessment":"Strong signal"},
                {"interface":"wlan1","level":"fail","assessment":"Weak signal: move closer to the access point"}
            ]),
        ),
        (
            "bufferbloat",
            serde_json::json!({"measurement":"partial","description":"One direction measured; overall grade unavailable","download_evidence":"measured","download_grade":"F","download_bloat_ms":450.2,"upload_evidence":"no_verified_transfer","upload_grade":"F","upload_bloat_ms":700}),
        ),
    ] {
        state.update(SectionEvent {
            key: section_key,
            status: None,
            value,
        });
    }
    let overview = state.overview();
    for expected in [
        "DNS hijack detected",
        "wlan1: Weak signal",
        "Download grade F",
    ] {
        assert!(
            overview
                .iter()
                .any(|reading| reading.label.starts_with("OBS FAIL")
                    && reading.value.contains(expected)),
            "missing finding: {expected}"
        );
    }
    assert!(!overview
        .iter()
        .any(|reading| reading.value.contains("Upload grade F")));
    assert!(overview
        .iter()
        .any(|reading| reading.label == "Finding scope"
            && reading.value.contains("Only core verdicts")));
    for section_key in ["dns_benchmark", "wifi", "bufferbloat"] {
        let section = state
            .sections
            .iter()
            .find(|section| section.key == section_key)
            .unwrap();
        assert_eq!(section.marker(), "FAIL");
        assert!(section.status.is_none() && !section.core);
    }
    let core_statuses: Vec<_> = state
        .sections
        .iter()
        .filter(|section| section.core)
        .map(|section| section.status.is_none())
        .collect();
    assert!(core_statuses.iter().all(|missing| *missing));
    let dns = state
        .sections
        .iter_mut()
        .find(|section| section.key == "dns_benchmark")
        .unwrap();
    dns.deadline = true;
    assert_eq!(dns.marker(), "TIME");
    assert!(!state
        .overview()
        .iter()
        .any(|reading| reading.value.contains("DNS hijack detected")));
}

#[test]
fn unmeasured_and_healthy_deep_data_do_not_create_findings() {
    for value in [
        serde_json::json!({"measurement":"unavailable","grade":"F","download_grade":"F","download_evidence":"no_verified_transfer","download_bloat_ms":500}),
        serde_json::json!({"measurement":"complete","grade":"A","download_grade":"A","download_evidence":"measured","download_bloat_ms":10}),
    ] {
        assert!(observation_findings("bufferbloat", &value).is_empty());
    }
    assert!(observation_findings(
        "wifi",
        &serde_json::json!([{"level":"ok","assessment":"Strong signal"}])
    )
    .is_empty());
    assert!(observation_findings("dns_benchmark", &serde_json::json!({"level":"fail"})).is_empty());
}

#[test]
fn ascii_grouped_chrome_avoids_typographic_separators_and_raw_keeps_evidence() {
    let mut state = Workspace::new();
    state.update(SectionEvent {
        key: "gateway",
        status: Some(DiagnosticResult::ok("Gateway", "Router — reachable")),
        value: serde_json::json!({"ip":"192.0.2.1", "note":"literal · evidence"}),
    });
    state.selected = state
        .sections
        .iter()
        .position(|section| section.key == "gateway")
        .unwrap();
    state.focus = Focus::Readings;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    let config = Config::default().with_ascii().with_colors(false);
    terminal
        .draw(|frame| draw(frame, &mut state, &config))
        .unwrap();
    let grouped: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(grouped.contains("Router - reachable"));
    assert!(!grouped.contains('—'));
    state.key(key(KeyCode::Char('r')));
    terminal
        .draw(|frame| draw(frame, &mut state, &config))
        .unwrap();
    let raw: String = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(|cell| cell.symbol())
        .collect();
    assert!(raw.contains("literal · evidence"));
}
