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
fn overview_lists_failures_before_successes_without_deep_verdicts() {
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
    assert!(readings
        .iter()
        .any(|r| r.label == "Issues to review" && r.value == "1"));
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
    render(&mut state, 80, 25);
    state.key(key(KeyCode::End));
    assert!(render(&mut state, 80, 25).contains("9999"));
    let anchor = state.positions[section_key];
    render(&mut state, 100, 40);
    state.key(key(KeyCode::Up));
    assert_ne!(state.positions[section_key], anchor);
}
