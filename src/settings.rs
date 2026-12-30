//! Small, account-local preferences. Explicit command flags take precedence in
//! the caller; reading a damaged preference file never needs to stop a scan.

use std::{
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
    Frame,
};
use serde::{Deserialize, Serialize};

use crate::render::workspace::{
    sanitize,
    terminal::{interactive, screen_supported, TerminalSession},
    wrap_text,
};

mod launcher;
pub mod speedqx;

const MAX_SETTINGS_BYTES: u64 = 16 * 1024;
const SETTINGS_VERSION: u8 = 1;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub plain: bool,
    pub ascii: bool,
    pub no_color: bool,
    pub skip_speed: bool,
}

#[derive(Serialize, Deserialize)]
struct Stored<P> {
    version: u8,
    #[serde(flatten)]
    preferences: P,
}

/// Resolve the current account's settings. Under sudo, the validated invoking
/// user owns this file, independent of root's HOME or inherited XDG variables.
pub fn path() -> io::Result<PathBuf> {
    #[cfg(unix)]
    {
        let user = crate::platform::invoking_user::InvokingUser::detect()?;
        if user.is_different_from_effective_user() {
            #[cfg(target_os = "macos")]
            let config = user.home().join("Library/Application Support");
            #[cfg(not(target_os = "macos"))]
            let config = user.home().join(".config");
            return Ok(config.join("nd300/settings.json"));
        }
    }
    let config = dirs::config_dir()
        .filter(|p| p.is_absolute())
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                "Cannot locate this account's configuration directory",
            )
        })?;
    Ok(config.join("nd300/settings.json"))
}

pub fn load() -> io::Result<Preferences> {
    read(&path()?)
}

fn read(path: &Path) -> io::Result<Preferences> {
    read_settings(path)
}

fn read_settings<P: serde::de::DeserializeOwned + Default>(path: &Path) -> io::Result<P> {
    let metadata = match fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(P::default()),
        Err(error) => return Err(error),
    };
    if !metadata.is_file() || metadata.len() > MAX_SETTINGS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Settings must be a regular file smaller than 16 KiB",
        ));
    }
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // Open the reparse point itself rather than following a racing link.
        options.custom_flags(0x0020_0000); // FILE_FLAG_OPEN_REPARSE_POINT
    }
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Settings are not a regular file",
        ));
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if file.metadata()?.file_attributes() & 0x400 != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Settings cannot be a reparse point",
            ));
        }
    }
    let mut bytes = Vec::new();
    file.take(MAX_SETTINGS_BYTES + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_SETTINGS_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Settings exceed 16 KiB",
        ));
    }
    let stored: Stored<P> = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if stored.version != SETTINGS_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Settings were written by an unsupported version",
        ));
    }
    Ok(stored.preferences)
}

fn save(preferences: Preferences) -> io::Result<()> {
    write(&path()?, preferences)
}

fn write(path: &Path, preferences: impl Serialize) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&Stored {
        version: SETTINGS_VERSION,
        preferences,
    })
    .map_err(io::Error::other)?;
    // Never replace a directory or link, even though atomic rename itself
    // would normally replace only the link and leave its target intact.
    match fs::symlink_metadata(path) {
        Ok(metadata) if !metadata.is_file() => {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Settings path is not a regular file",
            ))
        }
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    #[cfg(unix)]
    {
        crate::platform::invoking_user::InvokingUser::detect()?.write_private_atomic(path, &bytes)
    }
    #[cfg(not(unix))]
    {
        let parent = path.parent().ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "Settings path has no parent")
        })?;
        fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        temporary.write_all(&bytes)?;
        temporary.as_file().sync_all()?;
        temporary.persist(path).map_err(|error| error.error)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Plain,
    Ascii,
    NoColor,
    SkipSpeed,
}

const FIELDS: [Field; 4] = [Field::Plain, Field::Ascii, Field::NoColor, Field::SkipSpeed];

impl Field {
    fn title(self) -> &'static str {
        match self {
            Self::Plain => "Technician display",
            Self::Ascii => "Characters",
            Self::NoColor => "Colors",
            Self::SkipSpeed => "Speed test",
        }
    }
    fn hint(self) -> &'static str {
        match self {
            Self::Plain => "Choose the live workspace or a report printed into terminal scrollback.",
            Self::Ascii => "Use Unicode borders or simple ASCII borders in terminal output.",
            Self::NoColor => "Use colored status labels or monochrome terminal output.",
            Self::SkipSpeed => "Include the speed test or skip it by default. Explicit command flags override saved preferences.",
        }
    }
    fn choices(self) -> [&'static str; 2] {
        match self {
            Self::Plain => ["Live workspace", "Plain report"],
            Self::Ascii => ["Unicode", "ASCII"],
            Self::NoColor => ["Color", "Monochrome"],
            Self::SkipSpeed => ["Included", "Skipped"],
        }
    }
    fn get(self, p: Preferences) -> bool {
        match self {
            Self::Plain => p.plain,
            Self::Ascii => p.ascii,
            Self::NoColor => p.no_color,
            Self::SkipSpeed => p.skip_speed,
        }
    }
    fn set(self, p: &mut Preferences, value: bool) {
        match self {
            Self::Plain => p.plain = value,
            Self::Ascii => p.ascii = value,
            Self::NoColor => p.no_color = value,
            Self::SkipSpeed => p.skip_speed = value,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    None,
    Save(Preferences),
    Back,
    Quit,
    Interrupt,
}

struct Menu {
    preferences: Preferences,
    row: usize,
    chooser: bool,
    choice: usize,
    notice: String,
    list: ListState,
    nested: bool,
}

impl Menu {
    fn new(preferences: Preferences, notice: String) -> Self {
        Self {
            preferences,
            row: 0,
            chooser: false,
            choice: 0,
            notice,
            list: ListState::default(),
            nested: false,
        }
    }
    fn title(&self) -> &'static str {
        if !self.chooser {
            "Terminal settings"
        } else {
            FIELDS
                .get(self.row)
                .map(|field| field.title())
                .unwrap_or("Restore defaults")
        }
    }
    fn hint(&self) -> &'static str {
        FIELDS.get(self.row).map(|field| field.hint()).unwrap_or("Restore this account's original settings: live workspace, Unicode, color, and speed test included.")
    }
    fn items(&self) -> Vec<(String, String)> {
        if self.chooser {
            if let Some(&field) = FIELDS.get(self.row) {
                let selected = usize::from(field.get(self.preferences));
                field
                    .choices()
                    .iter()
                    .enumerate()
                    .map(|(i, choice)| {
                        (
                            choice.to_string(),
                            if i == selected {
                                "Current".into()
                            } else {
                                String::new()
                            },
                        )
                    })
                    .collect()
            } else {
                vec![
                    ("Keep current settings".into(), String::new()),
                    ("Restore defaults".into(), String::new()),
                ]
            }
        } else {
            FIELDS
                .iter()
                .map(|&field| {
                    (
                        field.title().into(),
                        field.choices()[usize::from(field.get(self.preferences))].into(),
                    )
                })
                .chain(std::iter::once(("Restore defaults".into(), String::new())))
                .collect()
        }
    }
    fn open(&mut self) {
        self.chooser = true;
        self.choice = FIELDS
            .get(self.row)
            .map(|field| usize::from(field.get(self.preferences)))
            .unwrap_or(0);
        self.notice.clear();
    }
    fn choose(&mut self) -> Action {
        let mut preferences = self.preferences;
        if let Some(&field) = FIELDS.get(self.row) {
            field.set(&mut preferences, self.choice != 0);
        } else if self.choice == 1 {
            preferences = Preferences::default();
        } else {
            self.chooser = false;
            return Action::None;
        }
        Action::Save(preferences)
    }
    fn saved(&mut self, preferences: Preferences) {
        self.preferences = preferences;
        self.chooser = false;
        self.notice = "Saved for this account. Command flags can override these settings.".into();
    }
    fn key(&mut self, key: KeyEvent) -> Action {
        if key.kind == KeyEventKind::Release {
            return Action::None;
        }
        if key.code == KeyCode::Char('c') && key.modifiers.contains(KeyModifiers::CONTROL) {
            return Action::Interrupt;
        }
        let selected = if self.chooser {
            &mut self.choice
        } else {
            &mut self.row
        };
        let last = if self.chooser { 1 } else { FIELDS.len() };
        match key.code {
            KeyCode::Char('q' | 'Q') => return Action::Quit,
            KeyCode::Esc if self.chooser => {
                self.chooser = false;
                self.notice.clear();
            }
            KeyCode::Esc if self.nested => return Action::Back,
            KeyCode::Esc => return Action::Quit,
            KeyCode::Up | KeyCode::Char('k') => *selected = selected.saturating_sub(1),
            KeyCode::Down | KeyCode::Char('j') => *selected = (*selected + 1).min(last),
            KeyCode::Home => *selected = 0,
            KeyCode::End => *selected = last,
            KeyCode::Left | KeyCode::Right if self.chooser => self.choice = 1 - self.choice,
            KeyCode::Left | KeyCode::Right if key.kind == KeyEventKind::Press => {
                if let Some(&field) = FIELDS.get(self.row) {
                    let mut preferences = self.preferences;
                    field.set(&mut preferences, !field.get(self.preferences));
                    return Action::Save(preferences);
                }
                self.open();
            }
            KeyCode::Enter if key.kind == KeyEventKind::Press => {
                if self.chooser {
                    return self.choose();
                } else {
                    self.open();
                }
            }
            _ => {}
        }
        Action::None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReportMode {
    User,
    Technician,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Start {
    Report(ReportMode),
    Configure,
}

fn start_page(preferences: Preferences) -> launcher::Page<Start> {
    launcher::Page {
        brand: "ND-300",
        title: "Network diagnostics",
        rows: vec![
            (
                "User",
                "Network summary".into(),
                Start::Report(ReportMode::User),
            ),
            (
                "Technician",
                if preferences.plain {
                    "Detailed report"
                } else {
                    "Live diagnostics"
                }
                .into(),
                Start::Report(ReportMode::Technician),
            ),
            ("Configure", "Terminal settings".into(), Start::Configure),
        ],
        info: if preferences.skip_speed {
            "Speed test skipped. Change this in Configure."
        } else {
            "Quick speed test included. Skip it in Configure."
        },
        back: None,
    }
}

/// Only bare interactive invocations come here. Drop the terminal session
/// before opening settings or entering the technician workspace.
pub fn start() -> io::Result<Option<(ReportMode, Preferences)>> {
    let mut selected = 0;
    loop {
        let prefs = report_preferences();
        let choice = launcher::Launcher::new(!prefs.no_color).pick(start_page(prefs), selected)?;
        match choice {
            Some(Start::Report(mode)) => return Ok(Some((mode, prefs))),
            Some(Start::Configure) => {
                if editor(true)? == Action::Quit {
                    return Ok(None);
                }
                selected = 2;
            }
            None => return Ok(None),
        }
    }
}

pub fn report_preferences() -> Preferences {
    load().unwrap_or_else(|error| {
        eprintln!("Settings unavailable ({error}). Using factory defaults.");
        Preferences::default()
    })
}

pub fn run() -> io::Result<()> {
    editor(false).map(|_| ())
}

fn editor(nested: bool) -> io::Result<Action> {
    if !interactive() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "nd300 config requires interactive input and output",
        ));
    }
    let (preferences, notice) = match load() {
        Ok(preferences) => (preferences, String::new()),
        Err(error) => (Preferences::default(), format!("Could not read saved settings: {error}. Showing factory defaults; choose a setting to save.")),
    };
    let mut menu = Menu::new(preferences, sanitize(&notice));
    menu.nested = nested;
    if screen_supported() {
        match TerminalSession::enter() {
            Ok(mut screen) => loop {
                if screen.interrupted() || !screen.active() {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Settings interrupted",
                    ));
                }
                let size = screen.terminal.size()?;
                if menu.nested && (size.width < 50 || size.height < 14) {
                    drop(screen);
                    return plain(&mut menu);
                }
                screen.terminal.draw(|frame| draw(frame, &mut menu))?;
                if !screen.active() {
                    return Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "Settings interrupted",
                    ));
                }
                if event::poll(std::time::Duration::from_millis(100))? {
                    if let Event::Key(key) = event::read()? {
                        match menu.key(key) {
                            action @ (Action::Quit | Action::Back) => return Ok(action),
                            Action::Interrupt => {
                                return Err(io::Error::new(
                                    io::ErrorKind::Interrupted,
                                    "Settings interrupted",
                                ))
                            }
                            Action::Save(preferences) => match save(preferences) {
                                Ok(()) => menu.saved(preferences),
                                Err(error) => {
                                    menu.notice =
                                        sanitize(&format!("Could not save settings: {error}"))
                                }
                            },
                            Action::None => {}
                        }
                    }
                }
            },
            Err(error) => {
                menu.notice = sanitize(&format!("Full-screen settings unavailable: {error}"))
            }
        }
    }
    plain(&mut menu)
}

fn plain(menu: &mut Menu) -> io::Result<Action> {
    loop {
        println!("\nND-300 / {}", menu.title());
        for (index, (label, value)) in menu.items().iter().enumerate() {
            println!("  {}. {}  {}", index + 1, label, value);
        }
        println!(
            "  0. {}",
            if menu.chooser || menu.nested {
                "Back"
            } else {
                "Exit"
            }
        );
        if !menu.notice.is_empty() {
            println!("{}", sanitize(&menu.notice));
        }
        print!("Choose a number: ");
        io::stdout().flush()?;
        let mut input = String::new();
        if io::stdin().read_line(&mut input)? == 0 {
            return Ok(Action::Quit);
        }
        let input = input.trim();
        if matches!(input, "q" | "Q" | "quit") {
            return Ok(Action::Quit);
        }
        if input == "0" {
            if menu.chooser {
                menu.chooser = false;
                menu.notice.clear();
                continue;
            }
            return Ok(if menu.nested {
                Action::Back
            } else {
                Action::Quit
            });
        }
        let Ok(number) = input.parse::<usize>() else {
            menu.notice = "Enter one of the listed numbers.".into();
            continue;
        };
        if number == 0 || number > menu.items().len() {
            menu.notice = "Enter one of the listed numbers.".into();
            continue;
        }
        if menu.chooser {
            menu.choice = number - 1;
            if let Action::Save(preferences) = menu.choose() {
                match save(preferences) {
                    Ok(()) => menu.saved(preferences),
                    Err(error) => {
                        menu.notice = sanitize(&format!("Could not save settings: {error}"))
                    }
                }
            }
        } else {
            menu.row = number - 1;
            menu.open();
        }
    }
}

fn draw(frame: &mut Frame, menu: &mut Menu) {
    let area = frame.area();
    if area.is_empty() {
        return;
    }
    let pad = u16::from(area.width >= 34) * 2;
    let width = area.width.saturating_sub(pad * 2).min(72);
    let height = area.height.min(17);
    let x = area.x + (area.width - width) / 2;
    let top = area.y + (area.height - height) / 2;
    let bottom = top + height;
    let accent = if menu.preferences.no_color {
        Style::default()
    } else {
        Style::default().fg(Color::Cyan)
    };
    let bold = Style::default().add_modifier(Modifier::BOLD);
    let brand = height >= 15 && width >= 28;
    let mut y = top;
    if brand {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from(Span::styled("  __", accent)),
                Line::from(vec![
                    Span::styled(" /_/|  ", accent),
                    Span::styled("QubeTX", bold),
                ]),
                Line::from(vec![Span::styled(" |_|/  ", accent), Span::raw("ND-300")]),
            ]),
            Rect::new(x, y, width, 3),
        );
        y += 4;
    }
    let footer_height = u16::from(height >= 3);
    if height >= 4 {
        let title = if !brand && !menu.chooser {
            "ND-300 settings"
        } else {
            menu.title()
        };
        frame.render_widget(Paragraph::new(title).style(bold), Rect::new(x, y, width, 1));
        y += if height >= 10 { 2 } else { 1 };
    }
    let hint_height = if height >= 10 {
        3
    } else {
        u16::from(!menu.notice.is_empty() && height >= 6)
    };
    let items = menu.items();
    let lines = items
        .iter()
        .map(|(label, value)| {
            // At narrow widths retain the whole setting name and value across
            // multiple lines; ListState still keeps the selected setting visible.
            let label = if value.is_empty() {
                label.clone()
            } else {
                format!("{label}: {value}")
            };
            ListItem::new(
                wrap_text(&label, width.saturating_sub(2).max(1) as usize)
                    .into_iter()
                    .map(|(line, _)| Line::from(line))
                    .collect::<Vec<_>>(),
            )
        })
        .collect::<Vec<_>>();
    menu.list
        .select(Some(if menu.chooser { menu.choice } else { menu.row }));
    frame.render_stateful_widget(
        List::new(lines)
            .highlight_symbol("> ")
            .highlight_style(bold.add_modifier(Modifier::REVERSED)),
        Rect::new(
            x,
            y,
            width,
            bottom.saturating_sub(y + footer_height + hint_height),
        ),
        &mut menu.list,
    );
    if hint_height != 0 {
        let hint = if menu.notice.is_empty() {
            menu.hint()
        } else {
            &menu.notice
        };
        let lines = wrap_text(hint, width as usize)
            .into_iter()
            .map(|(line, _)| Line::from(line))
            .collect::<Vec<_>>();
        frame.render_widget(
            Paragraph::new(lines),
            Rect::new(x, bottom - footer_height - hint_height, width, hint_height),
        );
    }
    if footer_height != 0 {
        let footer = if width < 40 {
            "Arrows  Enter  Esc"
        } else if menu.chooser {
            "Arrows Move   Enter Select   Esc Back"
        } else if menu.nested {
            "Enter Choose   Esc Back   Q Quit"
        } else {
            "Up/Down Move  Left/Right Cycle  Enter Choose  Esc Exit"
        };
        frame.render_widget(
            Paragraph::new(footer).style(accent),
            Rect::new(x, bottom - 1, width, 1),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::{backend::TestBackend, Terminal};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn start_menu_lists_user_first_and_tracks_current_settings() {
        for skip in [true, false] {
            let page = start_page(Preferences {
                plain: skip,
                skip_speed: skip,
                ..Default::default()
            });
            assert_eq!(page.rows[0].2, Start::Report(ReportMode::User));
            for (keys, expected) in [
                ("1", Some(Start::Report(ReportMode::User))),
                ("2", Some(Start::Report(ReportMode::Technician))),
                ("3", Some(Start::Configure)),
                ("0", None),
                ("q", None),
                ("invalid", None),
                ("", None),
            ] {
                let mut output = Vec::new();
                assert_eq!(page.plain(keys.as_bytes(), &mut output).unwrap(), expected);
                let text = String::from_utf8(output).unwrap();
                assert!(text.contains(if skip {
                    "Detailed report"
                } else {
                    "Live diagnostics"
                }));
                assert!(text.contains(if skip {
                    "Speed test skipped"
                } else {
                    "Quick speed test"
                }));
                assert!(text.lines().all(|line| line.len() <= 32), "{text}");
            }
        }
    }

    #[test]
    fn configure_returns_to_the_start_menu_only_on_back() {
        let mut menu = Menu::new(Preferences::default(), String::new());
        assert_eq!(menu.key(key(KeyCode::Esc)), Action::Quit);
        menu.nested = true;
        assert_eq!(menu.key(key(KeyCode::Enter)), Action::None);
        assert_eq!(menu.key(key(KeyCode::Esc)), Action::None);
        assert_eq!(menu.key(key(KeyCode::Esc)), Action::Back);
        assert_eq!(menu.key(key(KeyCode::Char('q'))), Action::Quit);
    }

    #[test]
    fn settings_are_bounded_versioned_and_round_trip_atomically() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("settings.json");
        assert_eq!(read(&file).unwrap(), Preferences::default());
        let wanted = Preferences {
            plain: true,
            no_color: true,
            ..Preferences::default()
        };
        write(&file, wanted).unwrap();
        assert_eq!(read(&file).unwrap(), wanted);
        fs::write(&file, b"{broken").unwrap();
        assert_eq!(read(&file).unwrap_err().kind(), io::ErrorKind::InvalidData);
        fs::write(&file, br#"{"version":99,"plain":true}"#).unwrap();
        assert_eq!(read(&file).unwrap_err().kind(), io::ErrorKind::InvalidData);
        fs::write(&file, vec![b' '; MAX_SETTINGS_BYTES as usize + 1]).unwrap();
        assert_eq!(read(&file).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(
            read(directory.path()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn arrows_cycle_and_enter_opens_a_chooser_with_back() {
        let mut menu = Menu::new(Preferences::default(), String::new());
        let Action::Save(prefs) = menu.key(key(KeyCode::Right)) else {
            panic!("expected setting cycle")
        };
        assert!(prefs.plain);
        menu.saved(prefs);
        assert_eq!(menu.key(key(KeyCode::Enter)), Action::None);
        assert!(menu.chooser);
        assert_eq!(menu.choice, 1);
        menu.key(key(KeyCode::Up));
        let Action::Save(prefs) = menu.key(key(KeyCode::Enter)) else {
            panic!("expected chooser save")
        };
        assert!(!prefs.plain);
        menu.saved(prefs);
        menu.key(key(KeyCode::Down));
        menu.key(key(KeyCode::Enter));
        menu.key(key(KeyCode::Esc));
        assert!(!menu.chooser);
        assert_eq!(menu.row, 1);
        assert_eq!(
            menu.key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL)),
            Action::Interrupt
        );
    }

    #[test]
    fn menus_render_without_panics_in_short_portrait_and_tiny_terminals() {
        for (width, height) in [(1, 1), (10, 4), (25, 8), (42, 90), (160, 8), (100, 40)] {
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            let mut menu = Menu::new(Preferences::default(), "Settings notice".into());
            menu.row = FIELDS.len();
            terminal.draw(|frame| draw(frame, &mut menu)).unwrap();
            menu.open();
            terminal.draw(|frame| draw(frame, &mut menu)).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn settings_refuse_links_without_modifying_the_target() {
        let directory = tempfile::tempdir().unwrap();
        let target = directory.path().join("target");
        let link = directory.path().join("settings.json");
        fs::write(&target, "untouched").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();
        assert!(read(&link).is_err());
        assert!(write(&link, Preferences::default()).is_err());
        assert_eq!(fs::read_to_string(target).unwrap(), "untouched");
    }
}
