//! The interactive SpeedQX launcher owns its consent setting. A direct test,
//! an ND-300 scan or a change to ND-300's preferences never uses this file.
use super::{interactive, screen_supported, TerminalSession};
use crate::speedtest::measurement_v6::profile;
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, Write};
use std::time::Duration;

#[derive(Default, Serialize, Deserialize)]
struct Permission {
    mlab_consent: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Test { deep: bool, mlab_consent: bool },
    Saved(bool),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Quick,
    Deep,
    Configure,
    Save(bool),
    Back,
    Quit,
}

struct Page {
    title: &'static str,
    rows: Vec<(&'static str, String, Action)>,
    info: &'static str,
    back: Action,
}

fn limits(deep: bool) -> String {
    let policy = profile(deep);
    let seconds = policy.cap_ms / 1000;
    let time = if seconds.is_multiple_of(60) {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    };
    format!(
        "up to {time} / {} GB",
        policy.default_max_bytes / 1_000_000_000
    )
}

impl Page {
    fn start(allowed: bool) -> Self {
        Self {
            title: "Internet speed test",
            rows: vec![
                ("Quick", limits(false), Action::Quick),
                ("Deep", limits(true), Action::Deep),
                (
                    "Configure",
                    format!("M-Lab {}", if allowed { "on" } else { "off" }),
                    Action::Configure,
                ),
            ],
            info: if allowed {
                "M-Lab publishes your IP address and results. Configure to opt out."
            } else {
                "Quick compares two networks. Deep repeats with more routes."
            },
            back: Action::Quit,
        }
    }

    fn configure(allowed: bool, standalone: bool) -> Self {
        let current = |on| {
            if on == allowed {
                "Current".into()
            } else {
                String::new()
            }
        };
        Self {
            title: "Configure / M-Lab",
            rows: vec![
                ("Off", current(false), Action::Save(false)),
                ("Allow and save", current(true), Action::Save(true)),
            ],
            info: "M-Lab publishes your IP address and test results. Your choice applies only to tests started from this menu.",
            back: if standalone { Action::Quit } else { Action::Back },
        }
    }

    fn draw(&self, frame: &mut Frame, selected: usize, color: bool) {
        let area = frame.area();
        let width = area.width.saturating_sub(4).min(64);
        let info = super::wrap_text(self.info, width as usize);
        let height = 5 + self.rows.len() as u16 + info.len() as u16;
        let x = area.x + (area.width - width) / 2;
        let y = area.y + area.height.saturating_sub(height) / 2;
        let accent = if color {
            Style::default().fg(Color::Cyan)
        } else {
            Style::default()
        };
        let mut lines = vec![
            Line::from(vec![
                Span::styled("SpeedQX", accent.bold()),
                Span::raw(format!("   {}", self.title)),
            ]),
            Line::default(),
        ];
        for (index, (name, detail, _)) in self.rows.iter().enumerate() {
            let active = index == selected;
            let cursor = if active { ">" } else { " " };
            let text = format!("{cursor} {}  {name:<16} {detail:<22}", index + 1);
            let style = if active {
                accent.bold().reversed()
            } else {
                Style::default()
            };
            lines.push(Line::styled(text, style));
        }
        lines.push(Line::default());
        lines.extend(info.into_iter().map(|(line, _)| Line::from(line)));
        lines.push(Line::default());
        lines.push(Line::styled(
            if self.back == Action::Back {
                "Up/Down   Enter Save   Esc Back   Q Quit"
            } else {
                "Up/Down   Enter Select   Esc Quit"
            },
            accent,
        ));
        frame.render_widget(Paragraph::new(lines), Rect::new(x, y, width, height));
    }

    fn plain(&self, mut input: impl BufRead, mut out: impl Write) -> io::Result<Action> {
        writeln!(out, "\nSpeedQX / {}", self.title)?;
        for (index, (name, detail, _)) in self.rows.iter().enumerate() {
            writeln!(out, "{} {name:<9} {detail}", index + 1)?;
        }
        for (line, _) in super::wrap_text(self.info, 32) {
            writeln!(out, "{line}")?;
        }
        loop {
            write!(
                out,
                "  Choose 1-{} or 0 to {}: ",
                self.rows.len(),
                if self.back == Action::Back {
                    "go back"
                } else {
                    "quit"
                }
            )?;
            out.flush()?;
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return Ok(Action::Quit);
            }
            match line.trim() {
                "0" => return Ok(self.back),
                "q" | "Q" => return Ok(Action::Quit),
                value => {
                    if let Some((_, _, action)) = value
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|row| self.rows.get(row))
                    {
                        return Ok(*action);
                    }
                }
            }
        }
    }
}

struct Launcher {
    screen: Option<TerminalSession>,
    color: bool,
}

impl Launcher {
    fn pick(&mut self, page: Page, mut selected: usize) -> io::Result<Action> {
        while let Some(screen) = self.screen.as_mut() {
            if screen.interrupted() || !screen.active() {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let size = screen.terminal.size()?;
            // Never ask for consent below a clipped disclosure.
            if size.width < 50 || size.height < 14 {
                self.screen = None;
                break;
            }
            screen
                .terminal
                .draw(|frame| page.draw(frame, selected, self.color))?;
            while !event::poll(Duration::from_millis(100))? {
                if screen.interrupted() || !screen.active() {
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
            let Event::Key(key) = event::read()? else {
                continue;
            };
            if key.kind != KeyEventKind::Press {
                continue;
            }
            match key.code {
                KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                    return Err(io::ErrorKind::Interrupted.into());
                }
                KeyCode::Esc | KeyCode::Char('0') => return Ok(page.back),
                KeyCode::Char('q' | 'Q') => return Ok(Action::Quit),
                KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => {
                    selected = (selected + 1).min(page.rows.len() - 1)
                }
                KeyCode::Enter => return Ok(page.rows[selected].2),
                KeyCode::Char(c @ '1'..='3') => {
                    if let Some((_, _, action)) = page.rows.get(c as usize - '1' as usize) {
                        return Ok(*action);
                    }
                }
                _ => {}
            }
        }
        page.plain(io::stdin().lock(), io::stdout().lock())
    }
}

pub fn run(config_only: bool, color: bool) -> io::Result<Outcome> {
    if !interactive() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "speedqx config requires an interactive terminal",
        ));
    }
    let path = super::path()
        .ok()
        .map(|path| path.with_file_name("speedqx.json"));
    let mut launcher = Launcher {
        screen: if screen_supported() {
            TerminalSession::enter().ok()
        } else {
            None
        },
        color,
    };
    choose(config_only, path.as_deref(), |page, selected| {
        launcher.pick(page, selected)
    })
}

fn choose(
    config_only: bool,
    path: Option<&std::path::Path>,
    mut pick: impl FnMut(Page, usize) -> io::Result<Action>,
) -> io::Result<Outcome> {
    let mut permission: Permission = path
        .and_then(|file| super::read_settings(file).ok())
        .unwrap_or_default();
    let mut configure = config_only;
    let mut selected = 0;
    loop {
        let allowed = permission.mlab_consent;
        let action = if configure {
            pick(Page::configure(allowed, config_only), usize::from(allowed))?
        } else {
            pick(Page::start(allowed), selected)?
        };
        match action {
            Action::Quit => return Ok(Outcome::Quit),
            Action::Quick | Action::Deep => {
                return Ok(Outcome::Test {
                    deep: action == Action::Deep,
                    mlab_consent: allowed,
                })
            }
            Action::Configure => {
                // A stray Enter after returning must not launch a transfer.
                selected = 2;
                configure = true;
            }
            Action::Back => configure = false,
            Action::Save(value) => {
                let file =
                    path.ok_or_else(|| io::Error::other("Cannot locate your settings folder"))?;
                permission.mlab_consent = value;
                super::write(file, &permission).map_err(|err| {
                    io::Error::new(
                        err.kind(),
                        format!("Could not save M-Lab permission: {err}"),
                    )
                })?;
                if config_only {
                    return Ok(Outcome::Saved(value));
                }
                configure = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn menu(path: &Path, config_only: bool, keys: &str) -> io::Result<Outcome> {
        let mut input = keys.as_bytes();
        choose(config_only, Some(path), |page, _| {
            page.plain(&mut input, io::sink())
        })
    }

    #[test]
    fn consent_is_explicit_saved_and_revocable_before_either_profile() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("speedqx.json");
        let quick = |mlab_consent| Outcome::Test {
            deep: false,
            mlab_consent,
        };
        let deep = |mlab_consent| Outcome::Test {
            deep: true,
            mlab_consent,
        };
        assert_eq!(menu(&file, false, "1\n").unwrap(), quick(false));
        assert_eq!(menu(&file, false, "3\n0\n2\n").unwrap(), deep(false));
        assert!(!file.exists());
        assert_eq!(menu(&file, false, "3\n2\n2\n").unwrap(), deep(true));
        assert_eq!(menu(&file, false, "1\n").unwrap(), quick(true));
        assert_eq!(menu(&file, true, "1\n").unwrap(), Outcome::Saved(false));
        assert_eq!(menu(&file, false, "2\n").unwrap(), deep(false));
        assert_eq!(menu(&file, true, "2\n").unwrap(), Outcome::Saved(true));
        assert_eq!(menu(&file, false, "3\n1\n1\n").unwrap(), quick(false));
    }

    #[test]
    fn cancellation_invalid_input_and_damaged_settings_never_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("speedqx.json");
        for keys in ["", "q\n", "0\n", "3\n", "3\nq\n", "3\ninvalid\n3\n"] {
            assert_eq!(menu(&file, false, keys).unwrap(), Outcome::Quit);
            assert!(!file.exists());
        }
        for contents in [
            "{broken",
            r#"{"version":99,"mlab_consent":true}"#,
            r#"{"version":1,"mlab_consent":"yes"}"#,
        ] {
            fs::write(&file, contents).unwrap();
            assert_eq!(
                menu(&file, false, "1\n").unwrap(),
                Outcome::Test {
                    deep: false,
                    mlab_consent: false
                }
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), contents);
        }
        assert!(menu(dir.path(), false, "3\n2\n1\n").is_err());
    }

    #[test]
    fn small_terminal_keeps_options_and_disclosure_visible() {
        for page in [
            Page::start(false),
            Page::start(true),
            Page::configure(false, false),
        ] {
            let mut out = Vec::new();
            page.plain("0\n".as_bytes(), &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(text.trim_start().lines().count() <= 9, "{text}");
            assert!(text.lines().all(|line| line.len() <= 32), "{text}");
            if page.back == Action::Back {
                assert!(text.contains("M-Lab publishes your IP address"));
                assert!(text.contains("test results"));
            } else {
                for label in [
                    "Quick",
                    "Deep",
                    "Configure",
                    "90 sec / 5 GB",
                    "10 min / 20 GB",
                ] {
                    assert!(text.contains(label), "{text}");
                }
            }
        }
    }
}
