//! Shared terminal input and layout. Each command defines its own choices.
//! A closed menu returns None, including when the input stream ends.
use super::{screen_supported, TerminalSession};
use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use ratatui::{
    layout::Rect,
    style::{Color, Style},
    text::{Line, Span},
    widgets::Paragraph,
    Frame,
};
use std::io::{self, BufRead, Write};
use std::time::Duration;

pub(super) struct Page<A> {
    pub brand: &'static str,
    pub title: &'static str,
    pub rows: Vec<(&'static str, String, A)>,
    pub info: &'static str,
    pub back: Option<A>,
}

impl<A: Copy> Page<A> {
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
                Span::styled(self.brand, accent.bold()),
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
            if self.back.is_some() {
                "Up/Down   Enter Save   Esc Back   Q Quit"
            } else {
                "Up/Down   Enter Select   Esc Quit"
            },
            accent,
        ));
        frame.render_widget(Paragraph::new(lines), Rect::new(x, y, width, height));
    }

    pub fn plain(&self, mut input: impl BufRead, mut out: impl Write) -> io::Result<Option<A>> {
        writeln!(out, "\n{} / {}", self.brand, self.title)?;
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
                if self.back.is_some() {
                    "go back"
                } else {
                    "quit"
                }
            )?;
            out.flush()?;
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return Ok(None);
            }
            match line.trim() {
                "0" => return Ok(self.back),
                "q" | "Q" => return Ok(None),
                value => {
                    if let Some((_, _, action)) = value
                        .parse::<usize>()
                        .ok()
                        .and_then(|n| n.checked_sub(1))
                        .and_then(|row| self.rows.get(row))
                    {
                        return Ok(Some(*action));
                    }
                    writeln!(out, "\nEnter one of the listed numbers.")?;
                }
            }
        }
    }
}

pub(super) struct Launcher {
    screen: Option<TerminalSession>,
    color: bool,
}

impl Launcher {
    pub fn new(color: bool) -> Self {
        Self {
            screen: if screen_supported() {
                TerminalSession::enter().ok()
            } else {
                None
            },
            color,
        }
    }

    pub fn pick<A: Copy>(&mut self, page: Page<A>, mut selected: usize) -> io::Result<Option<A>> {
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
                KeyCode::Char('q' | 'Q') => return Ok(None),
                KeyCode::Up | KeyCode::Char('k') => selected = selected.saturating_sub(1),
                KeyCode::Down | KeyCode::Char('j') => {
                    selected = (selected + 1).min(page.rows.len() - 1)
                }
                KeyCode::Enter => return Ok(Some(page.rows[selected].2)),
                KeyCode::Char(c @ '1'..='3') => {
                    if let Some((_, _, action)) = page.rows.get(c as usize - '1' as usize) {
                        return Ok(Some(*action));
                    }
                }
                _ => {}
            }
        }
        page.plain(io::stdin().lock(), io::stdout().lock())
    }
}
