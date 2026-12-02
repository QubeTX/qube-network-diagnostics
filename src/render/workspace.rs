//! A responsive, live view of the same diagnostic pass used by plain reports.

pub(super) mod print;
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
    render::{core_readings, deep_readings},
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
    kind: ReadingKind,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ReadingKind {
    #[default]
    Row,
    Heading,
    Summary,
}

impl Reading {
    fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            label: sanitize(&label.into()),
            value: sanitize(&value.into()),
            kind: ReadingKind::Row,
        }
    }
    fn heading(title: impl Into<String>) -> Self {
        Self {
            label: String::new(),
            value: sanitize(&title.into()),
            kind: ReadingKind::Heading,
        }
    }
    fn summary(value: impl Into<String>) -> Self {
        Self {
            label: String::new(),
            value: sanitize(&value.into()),
            kind: ReadingKind::Summary,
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
    observations: Vec<ObservationFinding>,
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
            observations: Vec::new(),
            revision: 0,
        }
    }
    fn set(&mut self, status: Option<DiagnosticResult>, value: Value) {
        self.revision = self.revision.wrapping_add(1);
        self.ready = true;
        self.status = status;
        self.deadline = self.status.as_ref().is_some_and(|s| s.timed_out);
        self.value = value;
        self.observations = if self.core {
            Vec::new()
        } else {
            observation_findings(self.key, &self.value)
        };
        self.readings.clear();
        if let Some(status) = &self.status {
            self.readings.push(Reading::summary(format!(
                "{}  {}",
                self.marker(),
                status.summary
            )));
            if let Some(detail) = &status.details {
                self.readings.push(Reading::new("Explanation", detail));
            }
            if status.timed_out {
                self.readings.push(Reading::new("Collection", "The check exceeded the scan deadline. This is not a confirmed subsystem failure."));
            }
        } else if let Some(finding) = self.observations.first() {
            self.readings.push(Reading::summary(format!(
                "{}  {}",
                status_label(Some(&finding.status)),
                finding.summary
            )));
        }
        let groups = if self.core && self.key != "speed" {
            core_readings::groups(self.key, &self.value)
        } else {
            deep_readings::groups(self.key, &self.value)
        };
        for group in groups {
            self.readings.push(Reading::heading(group.title));
            self.readings.extend(
                group
                    .rows
                    .into_iter()
                    .map(|(label, value)| Reading::new(label, value)),
            );
        }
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
        } else if let Some(status) = self.observed_status() {
            status_label(Some(status))
        } else if self.value.is_null() {
            "N/A"
        } else {
            "DATA"
        }
    }
    fn matches(&self, query: &str) -> bool {
        self.title.to_lowercase().contains(query)
            || self.readings.iter().any(|r| r.matches(query))
            || value_matches(&self.value, query)
    }
    fn observed_status(&self) -> Option<&DiagnosticStatus> {
        self.observations
            .iter()
            .min_by_key(|finding| severity_rank(&finding.status))
            .map(|finding| &finding.status)
    }
    fn display_status(&self) -> Option<&DiagnosticStatus> {
        if self.deadline || self.interrupted {
            return None;
        }
        self.status
            .as_ref()
            .map(|status| &status.status)
            .or_else(|| self.observed_status())
    }
    fn raw_readings(&self) -> Vec<Reading> {
        let mut readings = vec![Reading::heading("Raw evidence")];
        if self.interrupted || self.deadline {
            readings.extend(
                self.readings
                    .iter()
                    .filter(|reading| reading.label == "Collection")
                    .cloned(),
            );
        }
        if let Some(status) = &self.status {
            readings.push(Reading::summary(format!(
                "{}  {}",
                self.marker(),
                status.summary
            )));
        }
        flatten(&self.value, "", &mut readings);
        readings
    }
}

struct ObservationFinding {
    status: DiagnosticStatus,
    summary: String,
}

fn severity_rank(status: &DiagnosticStatus) -> u8 {
    match status {
        DiagnosticStatus::Fail => 0,
        DiagnosticStatus::Warn => 1,
        _ => 2,
    }
}

/// Deep collectors can identify important conditions without contributing to
/// the eight core exit verdicts. Preserve their explicit assessment and level.
fn observation_findings(key: &str, value: &Value) -> Vec<ObservationFinding> {
    if key == "bufferbloat" {
        return bufferbloat_findings(value);
    }
    let entries: Vec<_> = match value {
        Value::Array(entries) => entries.iter().collect(),
        Value::Object(_) => vec![value],
        _ => Vec::new(),
    };
    let array = value.is_array();
    let mut findings = Vec::new();
    for entry in entries {
        let status = match entry.get("level").and_then(Value::as_str) {
            Some("fail") => DiagnosticStatus::Fail,
            Some("warn") => DiagnosticStatus::Warn,
            _ if key == "tls_inspection"
                && entry.get("detected").and_then(Value::as_bool) == Some(true) =>
            {
                DiagnosticStatus::Warn
            }
            _ => continue,
        };
        let Some(reason) = ["assessment", "description", "summary"]
            .into_iter()
            .find_map(|field| {
                entry
                    .get(field)
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
            })
        else {
            continue;
        };
        let context = array
            .then(|| {
                ["interface", "label", "host", "target"]
                    .into_iter()
                    .find_map(|field| entry.get(field).and_then(Value::as_str))
            })
            .flatten();
        findings.push(ObservationFinding {
            status,
            summary: sanitize(&if let Some(context) = context {
                format!("{context}: {reason}")
            } else {
                reason.to_owned()
            }),
        });
    }
    findings.sort_by_key(|finding| severity_rank(&finding.status));
    findings
}

fn bufferbloat_findings(value: &Value) -> Vec<ObservationFinding> {
    let mut findings = Vec::new();
    for (direction, grade_field, evidence_field, delta_field) in [
        (
            "Download",
            "download_grade",
            "download_evidence",
            "download_bloat_ms",
        ),
        (
            "Upload",
            "upload_grade",
            "upload_evidence",
            "upload_bloat_ms",
        ),
    ] {
        if value.get(evidence_field).and_then(Value::as_str) != Some("measured") {
            continue;
        }
        let Some(delta) = value
            .get(delta_field)
            .and_then(Value::as_f64)
            .filter(|delta| delta.is_finite())
        else {
            continue;
        };
        let Some(grade) = value.get(grade_field).and_then(Value::as_str) else {
            continue;
        };
        let status = match grade {
            "F" => DiagnosticStatus::Fail,
            "C" | "D" => DiagnosticStatus::Warn,
            _ => continue,
        };
        let assessment = if grade == "F" {
            "severe observed bufferbloat"
        } else if grade == "D" {
            "significant observed bufferbloat"
        } else {
            "moderate observed bufferbloat"
        };
        findings.push(ObservationFinding { status, summary: format!("{direction} grade {grade}: {assessment}; loaded latency increased by {delta:.1} ms during verified traffic") });
    }
    findings.sort_by_key(|finding| severity_rank(&finding.status));
    findings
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
    kind: ReadingKind,
    label_width: usize,
    right: Option<Box<WrappedLine>>,
    column_width: usize,
}

struct WrappedCache {
    selected: usize,
    revision: u64,
    width: u16,
    query: String,
    raw: bool,
    unicode: bool,
    lines: Vec<WrappedLine>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Focus {
    Sections,
    Readings,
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
    raw_positions: BTreeMap<&'static str, Position>,
    raw: bool,
    use_unicode: bool,
    query: String,
    editing_search: bool,
    help: bool,
    guide: bool,
    help_scroll: usize,
    complete: bool,
    partial: bool,
    topology_timestamp: String,
    started: Instant,
    notice: String,
    detail_width: u16,
    detail_height: u16,
    revision: u64,
    reading_cache: Option<WrappedCache>,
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
            raw_positions: BTreeMap::new(),
            raw: false,
            use_unicode: true,
            query: String::new(),
            editing_search: false,
            help: false,
            guide: false,
            help_scroll: 0,
            complete: false,
            partial: false,
            topology_timestamp: String::new(),
            started: Instant::now(),
            notice: String::new(),
            detail_width: 40,
            detail_height: 10,
            revision: 0,
            reading_cache: None,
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
        self.notice.clear();
        self.revision = self.revision.wrapping_add(1);
    }
    fn visible(&self) -> Vec<usize> {
        let query = self.query.to_lowercase();
        let mut visible: Vec<_> = self
            .sections
            .iter()
            .enumerate()
            .filter(|(i, s)| *i == 0 || query.is_empty() || s.matches(&query))
            .map(|(i, _)| i)
            .collect();
        visible.sort_by_key(|&index| section_group(self.sections[index].key).0);
        visible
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
        self.find_reading();
    }
    fn find_reading(&mut self) {
        if self.query.is_empty() || self.selected == 0 {
            return;
        }
        let query = self.query.to_lowercase();
        let section = &self.sections[self.selected];
        // Search includes the complete evidence. Reveal raw mode only when a
        // value is absent from the curated readings; it is never the default.
        if !section
            .readings
            .iter()
            .any(|reading| reading.matches(&query))
            && value_matches(&section.value, &query)
        {
            self.raw = true;
        }
        let readings = if self.showing_raw() {
            Cow::Owned(section.raw_readings())
        } else {
            Cow::Borrowed(&section.readings)
        };
        let section_key = section.key;
        if let Some((reading, offset)) = readings.iter().enumerate().find_map(|(index, reading)| {
            let text = reading.text().to_lowercase();
            text.find(&query)
                .map(|offset| (index, text[..offset].chars().count()))
        }) {
            self.active_positions_mut()
                .insert(section_key, Position { reading, offset });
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
        if self.showing_raw() {
            Cow::Owned(section.raw_readings())
        } else {
            Cow::Borrowed(&section.readings)
        }
    }
    fn overview(&self) -> Vec<Reading> {
        let mut readings = Vec::new();
        let issues = self.findings();
        if issues.is_empty() {
            readings.push(Reading::summary(if self.complete {
                if self.partial {
                    "No confirmed issues; some observations are incomplete."
                } else {
                    "No warnings or failures detected."
                }
            } else {
                "No findings reported so far. Diagnostics are still running."
            }));
        } else {
            readings.push(Reading::heading("Needs attention"));
        }
        let deep_findings = issues.iter().any(|(section, _, _)| !section.core);
        for (section, status, summary) in issues {
            readings.push(Reading::new(
                format!(
                    "{}{} / {}",
                    if section.core { "" } else { "OBS " },
                    status_label(Some(status)),
                    section.title
                ),
                summary,
            ));
        }
        readings.push(Reading::heading("Connection"));
        for (key, label) in [
            ("adapters", "Link"),
            ("interfaces", "Local addresses"),
            ("gateway", "Gateway"),
            ("public_ip", "Public address"),
        ] {
            readings.push(Reading::new(label, self.snapshot(key)));
        }
        readings.push(Reading::heading("Performance"));
        readings.push(Reading::new("Internet latency", self.snapshot("latency")));
        readings.push(Reading::new("Throughput", self.snapshot("speed")));
        readings.push(Reading::new("Sustained loss", self.snapshot("packet_loss")));
        readings.push(Reading::heading("Reachability"));
        readings.push(Reading::new("DNS resolution", self.snapshot("dns")));
        readings.push(Reading::new("TCP connectivity", self.snapshot("ports")));
        let incomplete: Vec<_> = self
            .sections
            .iter()
            .filter(|s| s.deadline || s.interrupted)
            .collect();
        for section in incomplete {
            readings.push(Reading::new(
                format!("{} / {}", section.marker(), section.title),
                if section.interrupted {
                    "Network path changed; no completed observation for the original path."
                } else {
                    "Scan deadline reached; no completed observation."
                },
            ));
        }
        readings.push(Reading::heading("Scan coverage"));
        if deep_findings {
            readings.push(Reading::new("Finding scope", "OBS marks a deep observation to review. Only core verdicts determine the exit status."));
        }
        let core_ready = self
            .sections
            .iter()
            .filter(|s| s.core && s.ready && !s.deadline)
            .count();
        let ready = self
            .sections
            .iter()
            .filter(|s| !s.core && s.key != "overview" && s.ready && !s.deadline && !s.interrupted)
            .count();
        readings.push(Reading::new(
            "Collection",
            format!(
                "{core_ready}/{} core checks; {ready}/{} deep collectors finished",
                CORE_KEYS.len(),
                TECH_KEYS.len()
            ),
        ));
        if !self.complete {
            let pending = self
                .sections
                .iter()
                .filter(|s| s.key != "overview" && !s.ready)
                .map(|s| s.title.as_str())
                .collect::<Vec<_>>();
            readings.push(Reading::new(
                "In progress",
                if pending.len() <= 3 {
                    pending.join(", ")
                } else {
                    format!(
                        "{} checks collecting; live states appear in Sections",
                        pending.len()
                    )
                },
            ));
        }
        let unavailable = self
            .sections
            .iter()
            .filter(|s| {
                s.key != "overview"
                    && s.ready
                    && !s.deadline
                    && !s.interrupted
                    && (s.value.is_null()
                        || s.status
                            .as_ref()
                            .is_some_and(|r| r.status == DiagnosticStatus::Skip))
            })
            .map(|s| s.title.as_str())
            .collect::<Vec<_>>();
        if !unavailable.is_empty() {
            readings.push(Reading::new(
                "Unavailable / skipped",
                if unavailable.len() <= 3 {
                    unavailable.join(", ")
                } else {
                    format!(
                        "{} checks; browse N/A and SKIP sections for details",
                        unavailable.len()
                    )
                },
            ));
        }
        if !self.topology_timestamp.is_empty() {
            readings.push(Reading::new("Topology observed", &self.topology_timestamp));
        }
        readings
    }
    fn findings(&self) -> Vec<(&Section, &DiagnosticStatus, &str)> {
        let mut findings = Vec::new();
        for section in self
            .sections
            .iter()
            .filter(|section| !section.deadline && !section.interrupted)
        {
            if let Some(status) = &section.status {
                if matches!(
                    status.status,
                    DiagnosticStatus::Warn | DiagnosticStatus::Fail
                ) {
                    findings.push((section, &status.status, status.summary.as_str()));
                }
            }
            for observation in &section.observations {
                findings.push((section, &observation.status, observation.summary.as_str()));
            }
        }
        findings.sort_by_key(|(_, status, _)| severity_rank(status));
        findings
    }
    fn snapshot(&self, key: &str) -> String {
        let section = self
            .sections
            .iter()
            .find(|s| s.key == key)
            .expect("known snapshot key");
        if section.interrupted {
            return "Interrupted: network path changed".into();
        }
        if section.deadline {
            return "Incomplete: scan deadline reached".into();
        }
        if !section.ready {
            return "Collecting...".into();
        }
        if let Some(status) = &section.status {
            if section.key == "speed"
                && status.status == DiagnosticStatus::Ok
                && section
                    .value
                    .get("measurement")
                    .is_some_and(Value::is_object)
            {
                let download = section
                    .value
                    .pointer("/measurement/download/sustainedMbps")
                    .and_then(Value::as_f64);
                let upload = section
                    .value
                    .pointer("/measurement/upload/sustainedMbps")
                    .and_then(Value::as_f64);
                if download.is_none() && upload.is_none() {
                    return status.summary.clone();
                }
                let rate = |direction: &str| {
                    section
                        .value
                        .pointer(&format!("/measurement/{direction}/sustainedMbps"))
                        .and_then(Value::as_f64)
                        .map(|v| format!("{v:.1} Mbps"))
                        .unwrap_or_else(|| "unavailable".into())
                };
                return format!("Down {} / Up {}", rate("download"), rate("upload"));
            }
            return core_readings::headline(key, &section.value, status);
        }
        if key == "packet_loss" {
            if let Some(rows) = section.value.as_array() {
                if rows.is_empty() {
                    return "No completed endpoint measurements".into();
                }
                return rows
                    .iter()
                    .map(|row| {
                        let label = row
                            .get("label")
                            .and_then(Value::as_str)
                            .unwrap_or("Endpoint");
                        let loss = row
                            .get("loss_pct")
                            .and_then(Value::as_f64)
                            .map(|v| format!("{v:.1}% loss"))
                            .unwrap_or_else(|| "measurement unavailable".into());
                        format!("{label} {loss}")
                    })
                    .collect::<Vec<_>>()
                    .join(" / ");
            }
        }
        "Unavailable, unsupported, or skipped".into()
    }
    fn shortcuts(&self, width: u16) -> String {
        // Fit whole keyboard hints. At smaller widths, keep the available
        // report actions and help before secondary navigation hints.
        let mut hints = Vec::new();
        let mut remaining = usize::from(width);
        let mut offer = |hint: &'static str| {
            let cost = hint.len() + if hints.is_empty() { 0 } else { 2 };
            if cost <= remaining {
                remaining -= cost;
                hints.push(hint);
            }
        };
        offer("? help");
        if self.has_raw_evidence() {
            offer(if self.raw { "r grouped" } else { "r raw" });
        }
        if self.complete {
            offer("p print to terminal");
        }
        offer("j/k move");
        offer(if width < 62 {
            "Enter/Esc view"
        } else {
            "Tab pane"
        });
        offer("/ search");
        offer("i explain");
        offer("q quit");
        hints.join("  ")
    }

    fn has_raw_evidence(&self) -> bool {
        self.selected != 0 && !self.sections[self.selected].value.is_null()
    }

    fn showing_raw(&self) -> bool {
        self.raw && self.has_raw_evidence()
    }

    fn active_positions_mut(&mut self) -> &mut BTreeMap<&'static str, Position> {
        if self.showing_raw() {
            &mut self.raw_positions
        } else {
            &mut self.positions
        }
    }
    fn position(&self) -> Position {
        let positions = if self.showing_raw() {
            &self.raw_positions
        } else {
            &self.positions
        };
        positions
            .get(self.sections[self.selected].key)
            .copied()
            .unwrap_or_default()
    }
    fn wrapped(&mut self, width: u16) -> &[WrappedLine] {
        let revision = if self.selected == 0 {
            self.revision
        } else {
            self.sections[self.selected].revision
        };
        let cache = &self.reading_cache;
        if !cache.as_ref().is_some_and(|cache| {
            cache.selected == self.selected
                && cache.revision == revision
                && cache.width == width
                && cache.query == self.query
                && cache.raw == self.raw
                && cache.unicode == self.use_unicode
        }) {
            let readings = self.readings();
            let readings = if !self.use_unicode && !self.showing_raw() {
                Cow::Owned(
                    readings
                        .iter()
                        .map(|reading| Reading {
                            label: ascii_ui(&reading.label),
                            value: ascii_ui(&reading.value),
                            kind: reading.kind,
                        })
                        .collect::<Vec<_>>(),
                )
            } else {
                readings
            };
            let lines = wrap_readings(&readings, width.max(1), &self.query);
            let cache = WrappedCache {
                selected: self.selected,
                revision,
                width,
                query: self.query.clone(),
                raw: self.raw,
                unicode: self.use_unicode,
                lines,
            };
            self.reading_cache = Some(cache);
        }
        &self
            .reading_cache
            .as_ref()
            .expect("cache initialized above")
            .lines
    }
    fn scroll(&mut self, delta: isize) {
        if self.help || self.guide {
            self.help_scroll = self.help_scroll.saturating_add_signed(delta);
            return;
        }
        let width = self.detail_width;
        let height = self.detail_height as usize;
        let key = self.sections[self.selected].key;
        let position = self.position();
        let lines = self.wrapped(width.max(1));
        let limit = lines.len().saturating_sub(height.max(1));
        let current = line_at(lines, position).min(limit);
        let next = current.saturating_add_signed(delta).min(limit);
        let position = lines.get(next).map(|l| l.position).unwrap_or_default();
        self.active_positions_mut().insert(key, position);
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
        if self.help || self.guide {
            match key.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Enter | KeyCode::Char('q') => {
                    self.help = false;
                    self.guide = false;
                }
                KeyCode::Down | KeyCode::Char('j') => self.scroll(1),
                KeyCode::Up | KeyCode::Char('k') => self.scroll(-1),
                KeyCode::PageDown => self.scroll(self.detail_height.max(1) as isize),
                KeyCode::PageUp => self.scroll(-(self.detail_height.max(1) as isize)),
                KeyCode::Home => self.help_scroll = 0,
                KeyCode::End => self.help_scroll = usize::MAX,
                _ => {}
            }
            return Intent::None;
        }
        self.notice.clear();
        match key.code {
            KeyCode::Char('q') => return Intent::Quit,
            KeyCode::Char('p' | 'P') => return Intent::Print,
            KeyCode::Char('/') => {
                self.editing_search = true;
                self.focus = Focus::Sections;
            }
            KeyCode::Char('?') => {
                self.help = true;
                self.help_scroll = 0;
            }
            KeyCode::Char('i') => {
                self.guide = true;
                self.help_scroll = 0;
            }
            KeyCode::Char('r' | 'R') if self.has_raw_evidence() => {
                self.raw = !self.raw;
                self.focus = Focus::Readings;
                if self.showing_raw() {
                    self.find_reading();
                }
            }
            KeyCode::Char('r' | 'R') => {
                self.notice = if self.selected == 0 {
                    "Select a measurement section to view raw evidence."
                } else if !self.sections[self.selected].ready {
                    "Raw evidence is available when this check returns measurements."
                } else {
                    "This check has no raw measurements."
                }
                .into();
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => self.focus = Focus::Readings,
            KeyCode::Tab => {
                self.focus = match self.focus {
                    Focus::Sections => Focus::Readings,
                    _ => Focus::Sections,
                }
            }
            KeyCode::BackTab => {
                self.focus = match self.focus {
                    Focus::Readings => Focus::Sections,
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
    state.use_unicode = config.use_unicode;
    let compact = area.height < 15;
    let header = if compact { 1 } else { 2 };
    let footer = if area.height > 3 { 1 } else { 0 };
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
        let issues = state.findings().len();
        header_lines.push(Line::from(
            config
                .title
                .as_ref()
                .map(|title| sanitize(title))
                .unwrap_or_else(|| {
                    if issues == 0 {
                        if state.complete {
                            "Review the snapshot and browse individual measurements.".into()
                        } else {
                            "Results update as each check finishes.".into()
                        }
                    } else {
                        format!("{issues} findings to review")
                    }
                }),
        ));
    }
    frame.render_widget(Paragraph::new(header_lines), chunks[0]);
    state.ensure_selected();
    if state.help || state.guide {
        draw_help(frame, state, config, chunks[1]);
    } else {
        let mode = layout_mode(area);
        match mode {
            LayoutMode::Narrow => {
                if state.focus == Focus::Sections {
                    draw_sections(frame, state, config, chunks[1]);
                } else {
                    draw_readings(frame, state, config, chunks[1]);
                }
            }
            LayoutMode::Medium => {
                let panes = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Length(27), Constraint::Min(1)])
                    .split(chunks[1]);
                draw_sections(frame, state, config, panes[0]);
                draw_readings(frame, state, config, panes[1]);
            }
            LayoutMode::Wide => {
                let panes = Layout::default()
                    .direction(Direction::Horizontal)
                    .constraints([Constraint::Length(31), Constraint::Min(1)])
                    .split(chunks[1]);
                draw_sections(frame, state, config, panes[0]);
                draw_readings(frame, state, config, panes[1]);
            }
        }
    }
    if footer != 0 {
        let prompt = if state.help || state.guide {
            if area.width < 40 {
                "Esc back  j/k scroll".into()
            } else {
                "Esc back  j/k scroll  PgUp/Dn page".into()
            }
        } else if state.editing_search {
            format!("/{}  [Enter search / Esc clear]", sanitize(&state.query))
        } else if !state.notice.is_empty() {
            state.notice.clone()
        } else if !state.query.is_empty() {
            let filter = format!("Search: {}  Esc clear", sanitize(&state.query));
            let used = Line::from(filter.as_str()).width().saturating_add(2);
            let hints = state.shortcuts(usize::from(area.width).saturating_sub(used) as u16);
            if hints.is_empty() {
                filter
            } else {
                format!("{filter}  {hints}")
            }
        } else {
            state.shortcuts(area.width)
        };
        let lines = vec![Line::from(Span::styled(prompt, accent))];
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
    let mut items = Vec::new();
    let mut previous_group = "";
    let mut selected = None;
    for &index in &visible {
        let section = &state.sections[index];
        let group = section_group(section.key).1;
        if group != previous_group && !group.is_empty() {
            items.push(ListItem::new(Line::from(Span::styled(
                group,
                accent(config).add_modifier(Modifier::BOLD),
            ))));
        }
        previous_group = group;
        if index == state.selected {
            selected = Some(items.len());
        }
        let marker = if index == 0 || section.marker() == "DATA" {
            ""
        } else {
            section.marker()
        };
        let style = status_style(section.display_status(), config);
        let available = area.width.saturating_sub(4) as usize;
        let label = format!(
            "{}{}",
            section.title,
            if marker.is_empty() {
                String::new()
            } else {
                format!("  {marker}")
            }
        );
        items.push(ListItem::new(
            wrap_text(&label, available)
                .into_iter()
                .map(|(text, _)| Line::from(Span::styled(text, style)))
                .collect::<Vec<_>>(),
        ));
    }
    state.list.select(selected);
    let list = List::new(items)
        .block(panel(
            if state.query.is_empty() {
                "Sections".into()
            } else {
                format!("Sections ({count})")
            },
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

fn draw_readings(frame: &mut Frame, state: &mut Workspace, config: &Config, area: Rect) {
    let focused = state.focus == Focus::Readings;
    let section = &state.sections[state.selected];
    let title = if state.showing_raw() {
        format!("{} / raw evidence / r grouped", section.title)
    } else {
        section.title.clone()
    };
    let block = panel(title, focused, config);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    state.detail_width = inner.width;
    state.detail_height = inner.height;
    if inner.is_empty() {
        return;
    }
    let position = state.position();
    let wrapped = state.wrapped(inner.width);
    let start = line_at(wrapped, position).min(wrapped.len().saturating_sub(inner.height as usize));
    let lines: Vec<_> = wrapped
        .iter()
        .skip(start)
        .take(inner.height as usize)
        .map(|line| styled_line(line, config))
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
    ("Live collection", "All checks belong to one diagnostic pass. WAIT becomes a core verdict or a collected observation. Deep collectors with an explicit warning/failure assessment also show WARN/FAIL in Sections and appear as OBS findings in Overview. N/A means unavailable, unsupported, or skipped. TIME means unfinished at the deadline; PATH means interrupted by a changed network path. Only the eight core verdicts determine the exit code."),
    ("Sections", "Up/Down or j/k selects a section. Home/End goes to the first/last section. PgUp/PgDown moves a page. Enter or Right opens its readings."),
    ("Readings", "Up/Down or j/k scrolls every reading. PgUp/PgDown scrolls a page. Home/End jumps to the beginning/end. Long values wrap, including unbroken addresses and names."),
    ("Panes", "Tab and Shift+Tab move between sections and readings. Left or Esc returns to sections. Narrow and portrait windows show one pane at a time; Enter opens readings and Esc returns. Wide windows arrange measurement groups in columns."),
    ("Interpret results", "Press i from any section for its offline interpretation guide: what is measured, terminology, evidence limits, and practical follow-up. Scroll with j/k or PgUp/PgDown. Esc returns to the same selection and reading position. The same guides are available outside this workspace with nd300 explain [topic]."),
    ("Raw evidence", "Grouped readings are the default. Press r or R in a section with collected measurements to inspect every serialized observation, including fields that do not appear in the grouped summary. Press r again to return. Raw evidence works at every terminal size and keeps a separate scroll position."),
    ("Search", "Press / and type a reading, value, or section name. Enter applies the filter; matching sections remain in the list and matching readings are emphasized. Esc clears a filter. Ctrl+C always cancels, even in search."),
    ("Print", "After collection finishes, p or P closes this screen and prints the report into terminal scrollback. It uses the existing results and does not start another scan."),
    ("Close", "q closes the workspace. Closing during collection cancels the scan. Ctrl+C cancels with an interrupted exit. Esc closes this help or returns to sections before exiting."),
];

fn draw_help(frame: &mut Frame, state: &mut Workspace, config: &Config, area: Rect) {
    let guide = crate::reading_help::for_section(state.sections[state.selected].key);
    let title = if state.guide {
        "Esc back / Guide"
    } else {
        "Help / Esc back"
    };
    let block = panel(title, true, config);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let entries = if state.guide { guide.entries } else { HELP };
    let mut readings = entries
        .iter()
        .flat_map(|&(label, value)| [Reading::heading(label), Reading::new("", value)])
        .collect::<Vec<_>>();
    if state.guide {
        readings.insert(0, Reading::summary(guide.title));
    }
    let lines = wrap_single(&readings, inner.width.max(1), "", 0);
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
                .map(|l| styled_line(l, config))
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

fn section_group(key: &str) -> (u8, &'static str) {
    match key {
        "overview" => (0, ""),
        "adapters" | "interfaces" | "gateway" | "public_ip" | "wifi" | "dhcp_info"
        | "ipv6_info" | "mtu_info" | "vpn_info" => (1, "CONNECTION"),
        "latency" | "speed" | "packet_loss" | "bufferbloat" | "dns_benchmark"
        | "traffic_counters" | "adapter_hw_stats" => (2, "PERFORMANCE"),
        "dns" | "ports" | "route_path" | "path_mtu" | "captive_portal" | "tls_inspection"
        | "reverse_dns" => (3, "REACHABILITY"),
        "arp_table" | "routing_table" | "nat_analysis" | "arp_health" => (4, "ROUTING & NEIGHBORS"),
        _ => (5, "HOST & SERVICES"),
    }
}

pub(crate) fn section_title(key: &str) -> &str {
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

// Convert generated presentation punctuation, keeping non-ASCII device names
// and complete raw evidence intact. Each replacement occupies one text cell.
fn ascii_ui(value: &str) -> String {
    value
        .chars()
        .map(|ch| match ch {
            '·' | '•' => '|',
            '—' | '–' | '−' => '-',
            '→' | '⇒' => '>',
            '←' | '⇐' => '<',
            '↑' => '^',
            '↓' => 'v',
            '“' | '”' => '"',
            '‘' | '’' => '\'',
            '…' => '.',
            '\u{a0}' => ' ',
            other => other,
        })
        .collect()
}

fn flatten(value: &Value, path: &str, out: &mut Vec<Reading>) {
    match value {
        Value::Null if path.is_empty() => {}
        Value::Object(map) if !map.is_empty() => {
            for (key, value) in map {
                let name = raw_field_name(key);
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

fn value_matches(value: &Value, query: &str) -> bool {
    raw_value_matches(value, "", query)
}

fn raw_field_name(key: &str) -> String {
    match key {
        "sustained_mbps" | "sustainedMbps" => "sustained throughput (Mbps)".into(),
        "ceiling_mbps" | "ceilingMbps" => "repeatable ceiling (Mbps)".into(),
        "loaded_latency" | "loadedLatency" => "HTTP loaded delay".into(),
        _ => key.replace('_', " "),
    }
}

fn raw_value_matches(value: &Value, path: &str, query: &str) -> bool {
    if sanitize(path).to_lowercase().contains(query) {
        return true;
    }
    match value {
        Value::Object(map) => map.iter().any(|(key, value)| {
            let name = raw_field_name(key);
            let path = if path.is_empty() {
                name
            } else {
                format!("{path} / {name}")
            };
            raw_value_matches(value, &path, query)
        }),
        Value::Array(items) => items.iter().enumerate().any(|(index, value)| {
            let path = if path.is_empty() {
                format!("Entry {}", index + 1)
            } else {
                format!("{path} / {}", index + 1)
            };
            raw_value_matches(value, &path, query)
        }),
        Value::String(value) => sanitize(value).to_lowercase().contains(query),
        Value::Null => "unavailable".contains(query),
        other => other.to_string().to_lowercase().contains(query),
    }
}

/// Hard-wrap as necessary instead of losing unbroken values in Paragraph's
/// word wrapper. Offsets are character positions, so resize can retain a
/// reading anchor independently of its previous wrapped line count.
fn wrap_readings(readings: &[Reading], width: u16, query: &str) -> Vec<WrappedLine> {
    let starts: Vec<_> = readings
        .iter()
        .enumerate()
        .filter(|(_, r)| r.kind == ReadingKind::Heading)
        .map(|(i, _)| i)
        .collect();
    if width < 104 || starts.len() < 2 {
        return wrap_single(readings, width, query, 0);
    }
    let mut groups: Vec<_> = starts
        .iter()
        .enumerate()
        .map(|(i, &start)| (start, starts.get(i + 1).copied().unwrap_or(readings.len())))
        .collect();
    let mut prefix_end = starts[0];
    // Warnings always lead across the full width; ordinary measurement groups
    // can share a row once each column has enough room for complete values.
    if readings[starts[0]].value == "Needs attention" {
        prefix_end = groups.remove(0).1;
    }
    let mut lines = wrap_single(&readings[..prefix_end], width, query, 0);
    let column_width = (width as usize - 4) / 2;
    for pair in groups.chunks(2) {
        if !lines.is_empty() {
            lines.push(blank_line(pair[0].0));
        }
        let left = wrap_single(
            &readings[pair[0].0..pair[0].1],
            column_width as u16,
            query,
            pair[0].0,
        );
        if pair.len() == 1 {
            lines.extend(wrap_single(
                &readings[pair[0].0..pair[0].1],
                width,
                query,
                pair[0].0,
            ));
            continue;
        }
        let right = wrap_single(
            &readings[pair[1].0..pair[1].1],
            column_width as u16,
            query,
            pair[1].0,
        );
        let mut left = left.into_iter();
        let mut right = right.into_iter();
        loop {
            let lhs = left.next();
            let rhs = right.next();
            if lhs.is_none() && rhs.is_none() {
                break;
            }
            let mut line = lhs.unwrap_or_else(|| blank_line(pair[1].0));
            if line.text.is_empty() {
                if let Some(right) = &rhs {
                    line.position = right.position;
                }
            }
            line.column_width = column_width;
            line.right = rhs.map(Box::new);
            lines.push(line);
        }
    }
    lines
}

fn blank_line(reading: usize) -> WrappedLine {
    WrappedLine {
        text: String::new(),
        position: Position { reading, offset: 0 },
        matched: false,
        kind: ReadingKind::Row,
        label_width: 0,
        right: None,
        column_width: 0,
    }
}

fn wrap_single(readings: &[Reading], width: u16, query: &str, base: usize) -> Vec<WrappedLine> {
    let mut lines = Vec::new();
    let query = query.to_lowercase();
    let width = width.max(1) as usize;
    let label_width = if width >= 48 {
        readings
            .iter()
            .filter(|r| r.kind == ReadingKind::Row && !r.label.is_empty())
            .map(|r| Span::raw(&r.label).width())
            .filter(|&w| w <= width / 3)
            .max()
            .unwrap_or(0)
    } else {
        0
    };
    for (reading, item) in readings.iter().enumerate() {
        let reading = base + reading;
        let matched = !query.is_empty() && item.matches(&query);
        if item.kind == ReadingKind::Heading && !lines.is_empty() {
            lines.push(blank_line(reading));
        }
        let cells = Span::raw(&item.label).width();
        if item.kind == ReadingKind::Row
            && !item.label.is_empty()
            && cells <= label_width
            && label_width > 0
        {
            let padding = " ".repeat(label_width - cells);
            let prefix = format!("{}{padding}  ", item.label);
            for (index, (value, offset)) in wrap_text(&item.value, width - label_width - 2)
                .into_iter()
                .enumerate()
            {
                lines.push(WrappedLine {
                    text: format!(
                        "{}{value}",
                        if index == 0 {
                            prefix.clone()
                        } else {
                            " ".repeat(label_width + 2)
                        }
                    ),
                    position: Position {
                        reading,
                        offset: if index == 0 {
                            0
                        } else {
                            item.label.chars().count() + 2 + offset
                        },
                    },
                    matched,
                    kind: item.kind,
                    label_width: label_width + 2,
                    right: None,
                    column_width: 0,
                });
            }
        } else {
            for (text, offset) in wrap_text(&item.text(), width) {
                lines.push(WrappedLine {
                    text,
                    position: Position { reading, offset },
                    matched,
                    kind: item.kind,
                    label_width: 0,
                    right: None,
                    column_width: 0,
                });
            }
        }
    }
    lines
}

fn styled_line(line: &WrappedLine, config: &Config) -> Line<'static> {
    let fragment = |line: &WrappedLine| {
        let style = if line.matched {
            accent(config).add_modifier(Modifier::BOLD | Modifier::REVERSED)
        } else {
            match line.kind {
                ReadingKind::Heading => {
                    accent(config).add_modifier(Modifier::BOLD | Modifier::UNDERLINED)
                }
                ReadingKind::Summary => {
                    let status = if line.text.starts_with("FAIL ") {
                        Some(&DiagnosticStatus::Fail)
                    } else if line.text.starts_with("WARN ") {
                        Some(&DiagnosticStatus::Warn)
                    } else if line.text.starts_with("OK ") {
                        Some(&DiagnosticStatus::Ok)
                    } else {
                        None
                    };
                    status_style(status, config).add_modifier(Modifier::BOLD)
                }
                ReadingKind::Row => Style::default(),
            }
        };
        if line.label_width > 0 && !line.matched {
            let mut cells = 0;
            let split = line
                .text
                .char_indices()
                .find_map(|(index, ch)| {
                    if cells >= line.label_width {
                        Some(index)
                    } else {
                        cells += Span::raw(ch.to_string()).width();
                        None
                    }
                })
                .unwrap_or(line.text.len());
            vec![
                Span::styled(
                    line.text[..split].to_string(),
                    Style::default().add_modifier(Modifier::DIM),
                ),
                Span::styled(line.text[split..].to_string(), style),
            ]
        } else {
            vec![Span::styled(line.text.clone(), style)]
        }
    };
    let mut spans = fragment(line);
    if let Some(right) = &line.right {
        spans.push(Span::raw(
            " ".repeat(
                line.column_width
                    .saturating_sub(Span::raw(&line.text).width())
                    + 4,
            ),
        ));
        spans.extend(fragment(right));
    }
    Line::from(spans)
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
    // A wide row can carry readings from two groups. Search/resize anchors
    // refer to the original reading, independent of its visual column.
    if let Some((index, _)) = lines
        .iter()
        .enumerate()
        .filter_map(|(index, line)| {
            std::iter::once(line)
                .chain(line.right.as_deref())
                .find(|part| {
                    part.position.reading == position.reading
                        && part.position.offset <= position.offset
                        && !part.text.is_empty()
                })
                .map(|part| (index, part.position.offset))
        })
        .max_by_key(|(_, offset)| *offset)
    {
        return index;
    }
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
