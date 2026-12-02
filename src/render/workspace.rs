//! A responsive, live view of the same diagnostic pass used by plain reports.

pub(crate) mod terminal;

use std::{
    borrow::Cow,
    collections::BTreeMap,
    future::Future,
    io,
    time::{Duration, Instant},
};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, List, ListItem, ListState, Paragraph},
    Frame,
};
use serde_json::Value;
use tokio::sync::mpsc::UnboundedReceiver;

use crate::{
    config::Config,
    diagnostics::{
        live::{SectionEvent, CORE_KEYS, TECH_KEYS},
        DiagnosticResult, DiagnosticResults, DiagnosticStatus,
    },
};
use terminal::TerminalSession;

pub enum BrowseOutcome {
    Finished {
        results: Box<DiagnosticResults>,
        print: bool,
    },
    Interrupted,
}

/// Errors are returned only during setup, before `scan` is first polled. A
/// failed screen after that point finishes the *same* pass and requests a plain
/// report. This matters for callers falling back on terminals without a TUI.
pub async fn browse(
    config: &Config,
    mut events: UnboundedReceiver<SectionEvent>,
    scan: impl Future<Output = DiagnosticResults>,
) -> io::Result<BrowseOutcome> {
    let mut screen = TerminalSession::enter()?;
    let mut state = Workspace::new();
    screen
        .terminal
        .draw(|frame| draw(frame, &mut state, config))?;
    tokio::pin!(scan);
    let mut results = None;
    let mut channel_open = true;
    let mut last_elapsed = 0;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        if screen.interrupted() {
            return Ok(BrowseOutcome::Interrupted);
        }
        let mut screen_failed = false;
        let mut dirty = false;
        tokio::select! {
            biased;
            _ = tokio::signal::ctrl_c() => return Ok(BrowseOutcome::Interrupted),
            completed = &mut scan, if results.is_none() => {
                state.finish(&completed);
                results = Some(Box::new(completed));
                dirty = true;
            }
            update = events.recv(), if channel_open && results.is_none() => {
                if let Some(update) = update {
                    state.update(update);
                    for _ in 0..32 { if let Ok(update) = events.try_recv() { state.update(update); } else { break; } }
                    dirty = true;
                }
                else { channel_open = false; }
            }
            _ = tick.tick() => {
                // Crossterm reads stay on this task; no detached blocking reader
                // can consume keys after the alternate screen has closed.
                for _ in 0..32 {
                    // Crossterm's Unix TTY backend performs no poll for a
                    // zero timeout. Keep this positive and shorter than one frame.
                    match event::poll(Duration::from_millis(2)) {
                        Ok(false) => break,
                        Ok(true) => match event::read() {
                            Ok(Event::Key(key)) => { dirty = true; match state.key(key) {
                                Intent::None => {},
                                Intent::Quit => return Ok(match results {
                                    Some(results) => BrowseOutcome::Finished { results, print: false },
                                    None => BrowseOutcome::Interrupted,
                                }),
                                Intent::Interrupt => return Ok(BrowseOutcome::Interrupted),
                                Intent::Print if results.is_some() => return Ok(BrowseOutcome::Finished { results: results.take().expect("checked above"), print: true }),
                                Intent::Print => state.notice = "The report can be printed after collection finishes.".into(),
                            } },
                            Ok(Event::Resize(_, _)) => dirty = true,
                            Ok(_) => {},
                            Err(_) => { screen_failed = true; break; },
                        },
                        Err(_) => { screen_failed = true; break; },
                    }
                }
                let elapsed = state.started.elapsed().as_secs();
                if !state.complete && elapsed != last_elapsed { dirty = true; last_elapsed = elapsed; }
            }
        }
        screen_failed |= !screen.active();
        if !screen_failed && dirty {
            screen_failed = screen
                .terminal
                .draw(|frame| draw(frame, &mut state, config))
                .is_err();
        }
        if screen_failed {
            drop(screen);
            if let Some(results) = results {
                return Ok(BrowseOutcome::Finished {
                    results,
                    print: true,
                });
            }
            return Ok(tokio::select! {
                _ = crate::platform::interrupt_signal() => BrowseOutcome::Interrupted,
                completed = &mut scan => BrowseOutcome::Finished { results: Box::new(completed), print: true },
            });
        }
    }
}

#[derive(Clone)]
struct Reading {
    label: String,
    value: String,
}

impl Reading {
    fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: sanitize(&label.into()),
            value: sanitize(&value.into()),
        }
    }
    fn text(&self) -> String {
        if self.label.is_empty() {
            self.value.clone()
        } else {
            format!("{}: {}", self.label, self.value)
        }
    }
    fn matches(&self, query: &str) -> bool {
        self.label.to_lowercase().contains(query) || self.value.to_lowercase().contains(query)
    }
}

struct Section {
    key: &'static str,
    title: String,
    core: bool,
    ready: bool,
    deadline: bool,
    interrupted: bool,
    status: Option<DiagnosticResult>,
    value: Value,
    readings: Vec<Reading>,
    revision: u64,
}

impl Section {
    fn new(key: &'static str, core: bool) -> Self {
        Self {
            key,
            title: section_title(key).into(),
            core,
            ready: false,
            deadline: false,
            interrupted: false,
            status: None,
            value: Value::Null,
            readings: Vec::new(),
            revision: 0,
        }
    }
    fn set(&mut self, status: Option<DiagnosticResult>, value: Value) {
        self.revision = self.revision.wrapping_add(1);
        self.ready = true;
        self.status = status;
        self.value = value;
        self.readings.clear();
        if let Some(status) = &self.status {
            self.readings.push(Reading::new(
                status_label(Some(&status.status)),
                &status.summary,
            ));
            if let Some(detail) = &status.details {
                self.readings.push(Reading::new("Explanation", detail));
            }
            if status.timed_out {
                self.readings.push(Reading::new("Collection", "The check exceeded the scan deadline. This is not a confirmed subsystem failure."));
            }
        }
        flatten(&self.value, "", &mut self.readings);
        if self.value.is_null() {
            self.readings.push(Reading::new(
                "Readings",
                "Unavailable, unsupported, or skipped for this scan.",
            ));
        }
    }
    fn marker(&self) -> &'static str {
        if self.interrupted {
            "PATH"
        } else if self.deadline {
            "TIME"
        } else if !self.ready {
            "WAIT"
        } else if let Some(status) = &self.status {
            status_label(Some(&status.status))
        } else if self.value.is_null() {
            "N/A"
        } else {
            "DATA"
        }
    }
    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query) || self.readings.iter().any(|r| r.matches(query))
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Position {
    reading: usize,
    offset: usize,
}

struct WrappedLine {
    text: String,
    position: Position,
    matched: bool,
}

struct WrappedCache {
    selected: usize,
    revision: u64,
    width: u16,
    query: String,
    lines: Vec<WrappedLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Sections,
    Readings,
    Evidence,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Intent {
    None,
    Quit,
    Interrupt,
    Print,
}

struct Workspace {
    sections: Vec<Section>,
    selected: usize,
    list: ListState,
    focus: Focus,
    positions: BTreeMap<&'static str, Position>,
    evidence_position: Position,
    query: String,
    editing_search: bool,
    help: bool,
    help_scroll: usize,
    complete: bool,
    partial: bool,
    topology_timestamp: String,
    started: Instant,
    notice: String,
    detail_width: u16,
    detail_height: u16,
    evidence_width: u16,
    evidence_height: u16,
    revision: u64,
    reading_cache: Option<WrappedCache>,
    evidence_cache: Option<WrappedCache>,
}

impl Workspace {
    fn new() -> Self {
        let sections = std::iter::once(Section::new("overview", false))
            .chain(CORE_KEYS.iter().map(|&key| Section::new(key, true)))
            .chain(TECH_KEYS.iter().map(|&key| Section::new(key, false)))
            .collect();
        Self {
            sections,
            selected: 0,
            list: ListState::default(),
            focus: Focus::Sections,
            positions: BTreeMap::new(),
            evidence_position: Position::default(),
            query: String::new(),
            editing_search: false,
            help: false,
            help_scroll: 0,
            complete: false,
            partial: false,
            topology_timestamp: String::new(),
            started: Instant::now(),
            notice: String::new(),
            detail_width: 40,
            detail_height: 10,
            evidence_width: 30,
            evidence_height: 10,
            revision: 0,
            reading_cache: None,
            evidence_cache: None,
        }
    }
    fn update(&mut self, event: SectionEvent) {
        if self.complete {
            return;
        }
        if let Some(section) = self.sections.iter_mut().find(|s| s.key == event.key) {
            section.set(event.status, event.value);
            self.revision = self.revision.wrapping_add(1);
        }
    }
    fn finish(&mut self, results: &DiagnosticResults) {
        let value = serde_json::to_value(results).unwrap_or(Value::Null);
        let technician = value.get("technician");
        let contains_key = |field: &str, key: &str| {
            technician
                .and_then(|v| v.get(field))
                .and_then(Value::as_array)
                .is_some_and(|keys| keys.iter().any(|v| v.as_str() == Some(key)))
        };
        self.topology_timestamp = technician
            .and_then(|v| v.get("topology_timestamp"))
            .and_then(Value::as_str)
            .map(sanitize)
            .unwrap_or_default();
        let core = [
            (&results.adapters, "adapters"),
            (&results.interfaces, "interfaces"),
            (&results.gateway, "gateway"),
            (&results.dns, "dns"),
            (&results.public_ip, "public_ip"),
            (&results.latency, "latency"),
            (&results.speed, "speed"),
            (&results.ports, "ports"),
        ];
        for section in &mut self.sections[1..] {
            if section.core {
                let status = core
                    .iter()
                    .find(|(_, key)| *key == section.key)
                    .map(|(status, _)| (*status).clone());
                let field = match section.key {
                    "adapters" => "adapter_details".into(),
                    "interfaces" => "interface_details".into(),
                    "ports" => "port_details".into(),
                    key => format!("{key}_details"),
                };
                section.set(status, value.get(&field).cloned().unwrap_or(Value::Null));
                section.deadline = section.status.as_ref().is_some_and(|s| s.timed_out);
            } else {
                section.set(
                    None,
                    value
                        .get("technician")
                        .and_then(|v| v.get(section.key))
                        .cloned()
                        .unwrap_or(Value::Null),
                );
                section.deadline = contains_key("unfinished_checks", section.key);
                section.interrupted = contains_key("interrupted_checks", section.key);
                if section.deadline || section.interrupted {
                    section.readings.clear();
                    section.readings.push(Reading::new("Collection", if section.interrupted { "The selected network path changed during collection. No completed observation is available for the original path." } else { "This collector did not finish before the scan deadline. Its result is incomplete, not unsupported." }));
                }
            }
        }
        self.partial =
            results.timed_out || self.sections.iter().any(|s| s.deadline || s.interrupted);
        self.complete = true;
        self.revision = self.revision.wrapping_add(1);
    }
    fn visible(&self) -> Vec<usize> {
        let query = self.query.to_lowercase();
        self.sections
            .iter()
            .enumerate()
            .filter(|(i, s)| *i == 0 || query.is_empty() || s.matches(&query))
            .map(|(i, _)| i)
            .collect()
    }
    fn ensure_selected(&mut self) {
        let visible = self.visible();
        if !visible.contains(&self.selected) {
            self.selected = *visible.first().unwrap_or(&0);
        }
    }
    fn move_section(&mut self, delta: isize) {
        let visible = self.visible();
        let current = visible
            .iter()
            .position(|&i| i == self.selected)
            .unwrap_or(0);
        let target = current
            .saturating_add_signed(delta)
            .min(visible.len().saturating_sub(1));
        self.selected = visible[target];
        self.evidence_position = Position::default();
        self.find_reading();
    }
    fn find_reading(&mut self) {
        if self.query.is_empty() || self.selected == 0 {
            return;
        }
        let query = self.query.to_lowercase();
        let section = &self.sections[self.selected];
        if let Some((reading, offset)) =
            section
                .readings
                .iter()
                .enumerate()
                .find_map(|(index, reading)| {
                    let text = reading.text().to_lowercase();
                    text.find(&query)
                        .map(|offset| (index, text[..offset].chars().count()))
                })
        {
            self.positions
                .insert(section.key, Position { reading, offset });
        }
    }
    fn readings(&self) -> Cow<'_, [Reading]> {
        if self.selected == 0 {
            return Cow::Owned(self.overview());
        }
        let section = &self.sections[self.selected];
        if !section.ready {
            return Cow::Owned(vec![Reading::new("Collecting", "Readings appear here as this check finishes. You can browse other sections while the scan continues.")]);
        }
        Cow::Borrowed(&section.readings)
    }
    fn overview(&self) -> Vec<Reading> {
        let mut readings = Vec::new();
        let issue_count = self
            .sections
            .iter()
            .filter(|s| {
                s.status.as_ref().is_some_and(|r| {
                    matches!(r.status, DiagnosticStatus::Warn | DiagnosticStatus::Fail)
                })
            })
            .count();
        readings.push(Reading::new("Scan", if self.partial { "Finished with incomplete observations. Review TIME and PATH sections; press p to print the partial report." } else if self.complete { "Complete. Browse every section, or press p to print the full report." } else { "Running. Results appear as checks finish; navigation stays available." }));
        if !self.topology_timestamp.is_empty() {
            readings.push(Reading::new("Topology observed", &self.topology_timestamp));
        }
        readings.push(Reading::new("Issues to review", issue_count.to_string()));
        let mut core: Vec<_> = self.sections.iter().filter(|s| s.core).collect();
        core.sort_by_key(|s| match s.status.as_ref().map(|r| &r.status) {
            Some(DiagnosticStatus::Fail) => 0,
            Some(DiagnosticStatus::Warn) => 1,
            None => 2,
            Some(DiagnosticStatus::Skip) => 3,
            Some(DiagnosticStatus::Ok) => 4,
        });
        for section in core {
            readings.push(Reading::new(
                format!("{} / {}", section.marker(), section.title),
                section
                    .status
                    .as_ref()
                    .map(|r| r.summary.as_str())
                    .unwrap_or("Waiting for this check"),
            ));
        }
        let ready = self
            .sections
            .iter()
            .filter(|s| !s.core && s.key != "overview" && s.ready && !s.deadline && !s.interrupted)
            .count();
        readings.push(Reading::new(
            "Deep collections",
            format!(
                "{ready}/{} finished. These are evidence, not additional pass/fail verdicts.",
                TECH_KEYS.len()
            ),
        ));
        for section in self
            .sections
            .iter()
            .filter(|s| !s.core && s.key != "overview" && s.ready && !s.value.is_null())
        {
            let count = section.readings.len();
            readings.push(Reading::new(
                &section.title,
                format!("{count} readings available"),
            ));
        }
        if self.complete && issue_count == 0 {
            readings.push(Reading::new("Core results", "No warning or failure verdicts. Review skipped checks and unavailable evidence as needed."));
        }
        readings
    }
    fn evidence(&self) -> Vec<Reading> {
        let section = &self.sections[self.selected];
        let mut readings = vec![Reading::new("Section", &section.title)];
        if self.selected == 0 {
            readings.push(Reading::new("Verdicts", "Only the eight core diagnostic results determine the report exit code. Deep collections supply context."));
            readings.push(Reading::new("Navigation", "Enter opens readings. Tab moves between visible panes. Left or Esc returns to sections."));
        } else if let Some(status) = &section.status {
            readings.push(Reading::new("Verdict", status_label(Some(&status.status))));
            readings.push(Reading::new("Summary", &status.summary));
            if let Some(details) = &status.details {
                readings.push(Reading::new("Explanation", details));
            }
            if status.timed_out {
                readings.push(Reading::new(
                    "Deadline",
                    "This result represents an unfinished check, not a proven subsystem failure.",
                ));
            }
        } else {
            readings.push(Reading::new(
                "Collection",
                if section.interrupted {
                    "Interrupted by a changed network path"
                } else if section.deadline {
                    "Unfinished at the scan deadline"
                } else if !section.ready {
                    "Pending"
                } else if section.value.is_null() {
                    "Unavailable, unsupported, or skipped"
                } else {
                    "Available"
                },
            ));
            readings.push(Reading::new("Interpretation", "These observations have no independent pass/fail verdict. Compare them with related core results."));
        }
        if section.key == "speed" {
            readings.push(Reading::new("Sustained throughput", "Receiver-accounted throughput measured after warm-up. A repeatable ceiling is reported separately when supported."));
            readings.push(Reading::new("HTTP loaded delay", "HTTP round-trip measurements under load describe responsiveness; they are distinct from server TCP signals."));
        }
        if section.key == "bufferbloat" {
            readings.push(Reading::new("Loaded delay", "ICMP echo round-trip latency measured during HTTP transfers. Compare the idle and loaded observations for the same route."));
        }
        if !self.topology_timestamp.is_empty() {
            readings.push(Reading::new("Topology observed", &self.topology_timestamp));
        }
        let related: &[&str] = match section.key {
            "dns_cache" | "dns_benchmark" | "reverse_dns" | "tls_inspection" | "proxy_config" => {
                &["dns", "public_ip", "ports"]
            }
            "route_path" | "routing_table" | "arp_table" | "arp_health" | "nat_analysis"
            | "dhcp_info" => &["interfaces", "gateway", "public_ip"],
            "wifi" | "mtu_info" | "path_mtu" | "adapter_hw_stats" | "traffic_counters"
            | "ipv6_info" | "vpn_info" => &["adapters", "interfaces", "gateway"],
            "packet_loss" | "bufferbloat" => &["latency", "speed", "gateway"],
            _ => &["gateway", "dns", "latency"],
        };
        for key in related {
            if let Some(related) = self
                .sections
                .iter()
                .find(|s| s.key == *key && s.key != section.key)
            {
                readings.push(Reading::new(
                    format!("Related / {}", related.title),
                    related
                        .status
                        .as_ref()
                        .map(|r| format!("{} - {}", status_label(Some(&r.status)), r.summary))
                        .unwrap_or_else(|| "Waiting for this check".into()),
                ));
            }
        }
        readings
    }
    fn wrapped(&mut self, evidence: bool, width: u16) -> &[WrappedLine] {
        let revision = if evidence || self.selected == 0 {
            self.revision
        } else {
            self.sections[self.selected].revision
        };
        let cache = if evidence {
            &self.evidence_cache
        } else {
            &self.reading_cache
        };
        if !cache.as_ref().is_some_and(|cache| {
            cache.selected == self.selected
                && cache.revision == revision
                && cache.width == width
                && cache.query == self.query
        }) {
            let readings = if evidence {
                Cow::Owned(self.evidence())
            } else {
                self.readings()
            };
            let lines = wrap_readings(&readings, width.max(1), &self.query);
            let cache = WrappedCache {
                selected: self.selected,
                revision,
                width,
                query: self.query.clone(),
                lines,
            };
            if evidence {
                self.evidence_cache = Some(cache);
            } else {
                self.reading_cache = Some(cache);
            }
        }
        &if evidence {
            self.evidence_cache.as_ref()
        } else {
            self.reading_cache.as_ref()
        }
        .expect("cache initialized above")
        .lines
    }
    fn scroll(&mut self, delta: isize) {
        if self.help {
            self.help_scroll = self.help_scroll.saturating_add_signed(delta);
            return;
        }
        let evidence = self.focus == Focus::Evidence;
        let width = if evidence {
            self.evidence_width
        } else {
            self.detail_width
        };
        let height = if evidence {
            self.evidence_height
        } else {
            self.detail_height
        } as usize;
        let key = self.sections[self.selected].key;
        let position = if evidence {
            self.evidence_position
        } else {
            self.positions.get(key).copied().unwrap_or_default()
        };
        let lines = self.wrapped(evidence, width.max(1));
        let limit = lines.len().saturating_sub(height.max(1));
        let current = line_at(lines, position).min(limit);
        let next = current.saturating_add_signed(delta).min(limit);
        let position = lines.get(next).map(|l| l.position).unwrap_or_default();
        if evidence {
            self.evidence_position = position;
        } else {
            self.positions.insert(key, position);
        }
    }
    fn key(&mut self, key: KeyEvent) -> Intent {
        if key.kind == KeyEventKind::Release {
            return Intent::None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Intent::Interrupt;
        }
        if self.editing_search {
            match key.code {
                KeyCode::Esc => {
                    self.query.clear();
                    self.editing_search = false;
                }
                KeyCode::Enter => {
                    self.editing_search = false;
                    self.ensure_selected();
                    if self.selected == 0 && !self.query.is_empty() {
                        self.selected = self.visible().get(1).copied().unwrap_or(0);
                    }
                    self.find_reading();
                }
                KeyCode::Backspace => {
                    self.query.pop();
                }
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && !c.is_control()
                        && self.query.len() < 256 =>
                {
                    self.query.push(c);
                }
                _ => {}
            }
            return Intent::None;
        }
        if self.help {
            match key.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Enter | KeyCode::Char('q') => {
                    self.help = false
                }
                KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
                KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
                KeyCode::PageDown => self.scroll(self.detail_height.max(1) as isize),
                KeyCode::PageUp => self.scroll(-(self.detail_height.max(1) as isize)),
                _ => {}
            }
            return Intent::None;
        }
        self.notice.clear();
        match key.code {
            KeyCode::Char('q') => return Intent::Quit,
            KeyCode::Char('p') => return Intent::Print,
            KeyCode::Char('/') => {
                self.editing_search = true;
                self.focus = Focus::Sections;
            }
            KeyCode::Char('?') => {
                self.help = true;
                self.help_scroll = 0;
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => self.focus = Focus::Readings,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Sections => Focus::Readings,
                    Focus::Readings if self.evidence_width != 0 => Focus::Evidence,
                    _ => Focus::Sections,
                }
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Evidence => Focus::Readings,
                    Focus::Readings => Focus::Sections,
                    Focus::Sections if self.evidence_width != 0 => Focus::Evidence,
                    _ => Focus::Readings,
                }
            }
            KeyCode::Left | KeyCode::Char('h') => self.focus = Focus::Sections,
            KeyCode::Esc if self.focus != Focus::Sections => self.focus = Focus::Sections,
            KeyCode::Esc if !self.query.is_empty() => self.query.clear(),
            KeyCode::Esc => return Intent::Quit,
            KeyCode::Up | KeyCode::Char('k') if self.focus == Focus::Sections => {
                self.move_section(-1)
            }
            KeyCode::Down | KeyCode::Char('j') if self.focus == Focus::Sections => {
                self.move_section(1)
            }
            KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
            KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
            KeyCode::PageUp if self.focus == Focus::Sections => {
                self.move_section(-(self.detail_height.max(1) as isize))
            }
            KeyCode::PageDown if self.focus == Focus::Sections => {
                self.move_section(self.detail_height.max(1) as isize)
            }
            KeyCode::PageUp => self.scroll(-(self.detail_height.max(1) as isize)),
            KeyCode::PageDown => self.scroll(self.detail_height.max(1) as isize),
            KeyCode::Home if self.focus == Focus::Sections => self.move_section(isize::MIN),
            KeyCode::End if self.focus == Focus::Sections => self.move_section(isize::MAX),
            KeyCode::Home => self.scroll(isize::MIN),
            KeyCode::End => self.scroll(isize::MAX),
            _ => {}
        }
        Intent::None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayoutMode {
    Narrow,
    Medium,
    Wide,
}

fn layout_mode(area: Rect) -> LayoutMode {
    // Terminal cells are usually about twice as tall as they are wide.
    if area.width < 72 || area.height.saturating_mul(2) > area.width {
        LayoutMode::Narrow
    } else if area.width < 140 {
        LayoutMode::Medium
    } else {
        LayoutMode::Wide
    }
}

fn draw(frame: &mut Frame, state: &mut Workspace, config: &Config) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let compact = area.height < 15;
    let header = if compact { 1 } else { 3 };
    let footer = if area.height > 3 {
        if compact {
            1
        } else {
            2
        }
    } else {
        0
    };
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(header),
            Constraint::Min(1),
            Constraint::Length(footer),
        ])
        .split(area);
    let accent = accent(config);
    let ready = state
        .sections
        .iter()
        .skip(1)
        .filter(|s| s.ready && !s.deadline && !s.interrupted)
        .count();
    let total = state.sections.len() - 1;
    let phase = if state.partial {
        "PARTIAL"
    } else if state.complete {
        "COMPLETE"
    } else {
        "COLLECTING"
    };
    let title = format!(
        "ND-300 / TECHNICIAN   {phase}   {ready}/{total}   {}s",
        state.started.elapsed().as_secs()
    );
    let mut header_lines = vec![Line::from(Span::styled(
        title,
        accent.add_modifier(Modifier::BOLD),
    ))];
    if !compact {
        let issues = state
            .sections
            .iter()
            .filter(|s| {
                s.status.as_ref().is_some_and(|r| {
                    matches!(r.status, DiagnosticStatus::Warn | DiagnosticStatus::Fail)
                })
            })
            .count();
        header_lines.push(Line::from(
            config
                .title
                .as_ref()
                .map(|title| sanitize(title))
                .unwrap_or_else(|| format!("{issues} core warning/failure verdicts to review")),
        ));
        header_lines.push(Line::from(if state.complete {
            "Review the findings, then press p to print or q to close."
        } else {
            "Browse while diagnostics run. Waiting checks update in place."
        }));
    }
    frame.render_widget(Paragraph::new(header_lines), chunks[0]);
    state.ensure_selected();
    if state.help {
        draw_help(frame, state, config, chunks[1]);
    } else {
        let mode = layout_mode(area);
        if mode != LayoutMode::Wide && state.focus == Focus::Evidence {
            state.focus = Focus::Readings;
        }
        match mode {
            LayoutMode::Narrow => {
                state.evidence_width = 0;
                if state.focus == Focus::Sections {
                    draw_sections(frame, state, config, chunks[1]);
                } else {
                    draw_readings(frame, state, config, chunks[1], false);
                }
            }
            LayoutMode::Medium => {
                state.evidence_width = 0;
                let panes = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Length(27), Constraint::Min(1)])
                    .split(chunks[1]);
                draw_sections(frame, state, config, panes[0]);
                draw_readings(frame, state, config, panes[1], false);
            }
            LayoutMode::Wide => {
                let panes = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([
                        Constraint::Length(29),
                        Constraint::Percentage(52),
                        Constraint::Min(28),
                    ])
                    .split(chunks[1]);
                draw_sections(frame, state, config, panes[0]);
                draw_readings(frame, state, config, panes[1], false);
                draw_readings(frame, state, config, panes[2], true);
            }
        }
    }
    if footer != 0 {
        let prompt = if state.editing_search {
            format!("/{}  [Enter search / Esc clear]", sanitize(&state.query))
        } else if !state.notice.is_empty() {
            state.notice.clone()
        } else if !state.query.is_empty() {
            format!("Search: {}   / edit   Esc clear", sanitize(&state.query))
        } else if area.width < 62 {
            "j/k move  Enter/Esc view  / search  ? help  q quit".into()
        } else {
            "Arrows/j/k move  Tab pane  PgUp/Dn scroll  Enter/Esc view  / search  ? help  p print  q quit".into()
        };
        let mut lines = vec![Line::from(Span::styled(prompt, accent))];
        if footer > 1 {
            let section = &state.sections[state.selected];
            lines.push(Line::from(format!(
                "{} / {}  |  {}",
                state.selected + 1,
                state.sections.len(),
                section.title
            )));
        }
        frame.render_widget(Paragraph::new(lines), chunks[2]);
    }
}

fn panel<'a>(title: impl Into<Line<'a>>, focused: bool, config: &Config) -> Block<'a> {
    let block = Block::default()
        .borders(Borders::ALL)
        .title(title)
        .border_style(if focused {
            accent(config)
        } else {
            Style::default()
        });
    if config.use_unicode {
        block
    } else {
        block.border_set(ratatui::symbols::border::Set {
            top_left: "+",
            top_right: "+",
            bottom_left: "+",
            bottom_right: "+",
            vertical_left: "|",
            vertical_right: "|",
            horizontal_top: "-",
            horizontal_bottom: "-",
        })
    }
}

fn draw_sections(frame: &mut Frame, state: &mut Workspace, config: &Config, area: Rect) {
    let visible = state.visible();
    let count = visible.len();
    let items: Vec<_> = visible
        .iter()
        .map(|&index| {
            let section = &state.sections[index];
            let marker = if index == 0 { "HOME" } else { section.marker() };
            let style = status_style(section.status.as_ref().map(|r| &r.status), config);
            ListItem::new(Line::from(vec![
                Span::styled(format!("{marker:4} "), style),
                Span::raw(&section.title),
            ]))
        })
        .collect();
    state
        .list
        .select(visible.iter().position(|&i| i == state.selected));
    let list = List::new(items)
        .block(panel(
            format!("Sections ({count})"),
            state.focus == Focus::Sections,
            config,
        ))
        .highlight_symbol("> ")
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD));
    frame.render_stateful_widget(list, area, &mut state.list);
    if layout_mode(frame.area()) == LayoutMode::Narrow {
        state.detail_height = area.height.saturating_sub(2);
    }
}

fn draw_readings(
    frame: &mut Frame,
    state: &mut Workspace,
    config: &Config,
    area: Rect,
    evidence: bool,
) {
    let focused = state.focus
        == if evidence {
            Focus::Evidence
        } else {
            Focus::Readings
        };
    let title = if evidence {
        "Evidence & context".into()
    } else {
        state.sections[state.selected].title.clone()
    };
    let block = panel(title, focused, config);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if evidence {
        state.evidence_width = inner.width;
        state.evidence_height = inner.height;
    } else {
        state.detail_width = inner.width;
        state.detail_height = inner.height;
    }
    if inner.is_empty() {
        return;
    }
    let key = state.sections[state.selected].key;
    let position = if evidence {
        state.evidence_position
    } else {
        state.positions.get(key).copied().unwrap_or_default()
    };
    let wrapped = state.wrapped(evidence, inner.width);
    let start = line_at(wrapped, position).min(wrapped.len().saturating_sub(inner.height as usize));
    let lines: Vec<_> = wrapped
        .iter()
        .skip(start)
        .take(inner.height as usize)
        .map(|line| {
            Line::from(Span::styled(
                line.text.clone(),
                if line.matched {
                    accent(config).add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                },
            ))
        })
        .collect();
    frame.render_widget(Paragraph::new(lines), inner);
    if wrapped.len() > inner.height as usize && area.width > 14 && area.height > 2 {
        let progress = format!(
            " {}-{}/{} ",
            start + 1,
            (start + inner.height as usize).min(wrapped.len()),
            wrapped.len()
        );
        let width = progress.len().min(area.width.saturating_sub(2) as usize) as u16;
        frame.render_widget(
            Paragraph::new(progress).style(accent(config)),
            Rect::new(area.right() - width - 1, area.bottom() - 1, width, 1),
        );
    }
}

const HELP: &[(&str, &str)] = &[
    ("Live collection", "All checks belong to one diagnostic pass. WAIT becomes a core verdict or DATA when its collector finishes. N/A means unavailable, unsupported, or skipped. TIME means unfinished at the deadline; PATH means interrupted by a changed network path. Deep collections do not determine the exit code."),
    ("Sections", "Up/Down or j/k selects a section. Home/End goes to the first/last section. PgUp/PgDown moves a page. Enter or Right opens its readings."),
    ("Readings", "Up/Down or j/k scrolls every reading. PgUp/PgDown scrolls a page. Home/End jumps to the beginning/end. Long values wrap, including unbroken addresses and names."),
    ("Panes", "Tab and Shift+Tab move focus between visible panes. Left or Esc returns to sections. Narrow and portrait windows show one pane at a time; Enter opens readings and Esc returns. Wider windows add a contextual evidence pane."),
    ("Search", "Press / and type a reading, value, or section name. Enter applies the filter; matching sections remain in the list and matching readings are emphasized. Esc clears a filter. Ctrl+C always cancels, even in search."),
    ("Print", "After collection finishes, p closes this screen and prints the full technician report into terminal scrollback. It uses the existing results and does not start another scan."),
    ("Close", "q closes the workspace. Closing during collection cancels the scan. Ctrl+C cancels with an interrupted exit. Esc closes this help or returns to sections before exiting."),
];

fn draw_help(frame: &mut Frame, state: &mut Workspace, config: &Config, area: Rect) {
    let block = panel("Help / Esc back", true, config);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let readings = HELP
        .iter()
        .map(|&(label, value)| Reading::new(label, value))
        .collect::<Vec<_>>();
    let lines = wrap_readings(&readings, inner.width.max(1), "");
    state.detail_height = inner.height;
    state.help_scroll = state
        .help_scroll
        .min(lines.len().saturating_sub(inner.height as usize));
    frame.render_widget(
        Paragraph::new(
            lines
                .iter()
                .skip(state.help_scroll)
                .take(inner.height as usize)
                .map(|l| Line::from(l.text.clone()))
                .collect::<Vec<_>>(),
        ),
        inner,
    );
}

fn accent(config: &Config) -> Style {
    if config.use_colors {
        Style::default().fg(Color::Cyan)
    } else {
        Style::default()
    }
}
fn status_style(status: Option<&DiagnosticStatus>, config: &Config) -> Style {
    if !config.use_colors {
        return Style::default();
    }
    Style::default().fg(match status {
        Some(DiagnosticStatus::Fail) => Color::Red,
        Some(DiagnosticStatus::Warn) => Color::Yellow,
        Some(DiagnosticStatus::Ok) => Color::Green,
        _ => Color::Gray,
    })
}
fn status_label(status: Option<&DiagnosticStatus>) -> &'static str {
    match status {
        Some(DiagnosticStatus::Ok) => "OK",
        Some(DiagnosticStatus::Warn) => "WARN",
        Some(DiagnosticStatus::Fail) => "FAIL",
        Some(DiagnosticStatus::Skip) => "SKIP",
        None => "DATA",
    }
}

fn section_title(key: &str) -> &str {
    match key {
        "overview" => "Overview",
        "adapters" => "Network adapters",
        "interfaces" => "IP configuration",
        "gateway" => "Gateway",
        "dns" => "DNS resolution",
        "public_ip" => "Public IP",
        "latency" => "Latency",
        "speed" => "Speed test",
        "ports" => "Port connectivity",
        "arp_table" => "ARP table",
        "routing_table" => "Routing table",
        "active_connections" => "Active connections",
        "listening_ports" => "Listening ports",
        "dhcp_info" => "DHCP leases",
        "protocol_stats" => "Protocol statistics",
        "adapter_hw_stats" => "Adapter counters",
        "proxy_config" => "Proxy configuration",
        "vpn_info" => "VPN adapters",
        "firewall_info" => "Firewall",
        "dns_cache" => "DNS cache",
        "ipv6_info" => "IPv6",
        "mtu_info" => "Interface MTU",
        "connection_states" => "Connection states",
        "bufferbloat" => "Bufferbloat",
        "reverse_dns" => "Reverse DNS",
        "tls_inspection" => "TLS inspection",
        "traffic_counters" => "Traffic counters",
        "route_path" => "Route path",
        "packet_loss" => "Packet loss",
        "nat_analysis" => "NAT analysis",
        "wifi" => "Wi-Fi",
        "dns_benchmark" => "DNS benchmark",
        "captive_portal" => "Captive portal",
        "clock_sync" => "Clock synchronization",
        "path_mtu" => "Path MTU",
        "arp_health" => "ARP health",
        _ => key,
    }
}

/// Remove terminal controls before text reaches either a cell or the numbered
/// settings fallback. Escape and bidi controls are rendered as visible escapes.
pub(crate) fn sanitize(value: &str) -> String {
    let mut clean = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\n' => clean.push('\n'),
            '\t' => clean.push_str("    "),
            c if c.is_control()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}') =>
            {
                clean.push_str(&format!("\\u{{{:x}}}", c as u32))
            }
            c => clean.push(c),
        }
    }
    clean
}

fn flatten(value: &Value, path: &str, out: &mut Vec<Reading>) {
    match value {
        Value::Null if path.is_empty() => {}
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                let name = match key.as_str() {
                    "sustained_mbps" | "sustainedMbps" => "sustained throughput (Mbps)".into(),
                    "ceiling_mbps" | "ceilingMbps" => "repeatable ceiling (Mbps)".into(),
                    "loaded_latency" | "loadedLatency" => "HTTP loaded delay".into(),
                    _ => key.replace('_', " "),
                };
                let path = if path.is_empty() {
                    name
                } else {
                    format!("{path} / {name}")
                };
                flatten(value, &path, out);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for (index, value) in items.iter().enumerate() {
                let path = if path.is_empty() {
                    format!("Entry {}", index + 1)
                } else {
                    format!("{path} / {}", index + 1)
                };
                flatten(value, &path, out);
            }
        }
        Value::String(value) => out.push(Reading::new(
            path,
            if value.is_empty() { "(empty)" } else { value },
        )),
        Value::Null => out.push(Reading::new(path, "Unavailable")),
        Value::Array(_) => out.push(Reading::new(path, "No entries")),
        Value::Object(_) => out.push(Reading::new(path, "No fields")),
        other => out.push(Reading::new(path, other.to_string())),
    }
}

/// Hard-wrap as necessary instead of losing unbroken values in Paragraph's
/// word wrapper. Offsets are character positions, so resize can retain a
/// reading anchor independently of its previous wrapped line count.
fn wrap_readings(readings: &[Reading], width: u16, query: &str) -> Vec<WrappedLine> {
    let mut lines = Vec::new();
    let query = query.to_lowercase();
    for (reading, item) in readings.iter().enumerate() {
        let matched = !query.is_empty() && item.matches(&query);
        for (text, offset) in wrap_text(&item.text(), width.max(1) as usize) {
            lines.push(WrappedLine {
                text,
                position: Position { reading, offset },
                matched,
            });
        }
        lines.push(WrappedLine {
            text: String::new(),
            position: Position {
                reading,
                offset: usize::MAX,
            },
            matched: false,
        });
    }
    lines
}

pub(crate) fn wrap_text(text: &str, width: usize) -> Vec<(String, usize)> {
    let width = width.max(1);
    let mut lines = Vec::new();
    let mut offset = 0;
    for paragraph in text.split('\n') {
        let span = Span::raw(paragraph);
        let graphemes: Vec<_> = span
            .styled_graphemes(Style::default())
            .map(|g| g.symbol)
            .collect();
        if graphemes.is_empty() {
            lines.push((String::new(), offset));
        }
        let mut begin = 0;
        while begin < graphemes.len() {
            let mut end = begin;
            let mut cells = 0;
            while end < graphemes.len() {
                let size = Span::raw(graphemes[end]).width();
                if cells + size > width && end > begin {
                    break;
                }
                cells += size;
                end += 1;
            }
            // Prefer a word boundary, but hard-wrap long unbroken values.
            // Keep whitespace so concatenating wrapped text is lossless.
            if end < graphemes.len() {
                if let Some(space) = (begin..end)
                    .rev()
                    .find(|&i| graphemes[i].chars().all(char::is_whitespace))
                {
                    end = space + 1;
                }
            }
            let line = graphemes[begin..end].concat();
            let count = line.chars().count();
            lines.push((line, offset));
            offset += count;
            begin = end;
        }
        offset += 1; // the explicit newline between paragraphs
    }
    lines
}

fn line_at(lines: &[WrappedLine], position: Position) -> usize {
    lines
        .iter()
        .rposition(|line| {
            line.position.reading < position.reading
                || (line.position.reading == position.reading
                    && line.position.offset <= position.offset)
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests;
