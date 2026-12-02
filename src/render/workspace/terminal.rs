//! Shared terminal lifetime for the workspace and settings menu.

use std::io::{self, IsTerminal};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Once,
};

use crossterm::{
    cursor::{Hide, MoveTo, Show},
    execute,
    terminal::{
        disable_raw_mode, enable_raw_mode, Clear, ClearType, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{backend::CrosstermBackend, Terminal};

static ACTIVE: AtomicBool = AtomicBool::new(false);
static PANIC_HOOK: Once = Once::new();
#[cfg(windows)]
static CONSOLE_MODES: std::sync::Mutex<Option<[(isize, u32); 2]>> = std::sync::Mutex::new(None);

pub(crate) fn interactive() -> bool {
    io::stdin().is_terminal() && io::stdout().is_terminal()
}

pub(crate) fn screen_supported() -> bool {
    interactive() && std::env::var("TERM").as_deref() != Ok("dumb")
}

fn restore() {
    if ACTIVE.swap(false, Ordering::SeqCst) {
        let _ = execute!(io::stdout(), Show, LeaveAlternateScreen);
        let _ = disable_raw_mode();
        #[cfg(windows)]
        if let Ok(mut modes) = CONSOLE_MODES.lock() {
            if let Some(snapshot) = modes.take() {
                for (handle, flags) in snapshot {
                    // SAFETY: standard handles were captured before raw mode;
                    // restoring their original flags does not take ownership.
                    unsafe {
                        winapi::um::consoleapi::SetConsoleMode(handle as _, flags);
                    }
                }
            }
        }
    }
}

pub(crate) struct TerminalSession {
    pub(crate) terminal: Terminal<CrosstermBackend<io::Stdout>>,
    signals: TerminationSignals,
}

struct TerminationSignals {
    #[cfg(unix)]
    interrupted: std::sync::Arc<AtomicBool>,
    #[cfg(unix)]
    registrations: Vec<signal_hook::SigId>,
}

impl TerminationSignals {
    fn new() -> io::Result<Self> {
        let mut signals = Self {
            #[cfg(unix)]
            interrupted: std::sync::Arc::new(AtomicBool::new(false)),
            #[cfg(unix)]
            registrations: Vec::new(),
        };
        #[cfg(unix)]
        for signal in [
            signal_hook::consts::SIGINT,
            signal_hook::consts::SIGTERM,
            signal_hook::consts::SIGHUP,
        ] {
            signals.registrations.push(signal_hook::flag::register(
                signal,
                signals.interrupted.clone(),
            )?);
        }
        // Windows has no Unix signals; avoid a mutable binding there.
        #[cfg(not(unix))]
        let _ = &mut signals;
        Ok(signals)
    }
    fn interrupted(&self) -> bool {
        #[cfg(unix)]
        {
            self.interrupted.load(Ordering::SeqCst)
        }
        #[cfg(not(unix))]
        {
            false
        }
    }
}

impl Drop for TerminationSignals {
    fn drop(&mut self) {
        #[cfg(unix)]
        for registration in self.registrations.drain(..) {
            signal_hook::low_level::unregister(registration);
        }
    }
}

struct RestoreGuard;

impl Drop for RestoreGuard {
    fn drop(&mut self) {
        restore();
    }
}

impl TerminalSession {
    pub(crate) fn enter() -> io::Result<Self> {
        if !screen_supported() {
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "A full-screen view requires an interactive terminal",
            ));
        }
        let signals = TerminationSignals::new()?;
        PANIC_HOOK.call_once(|| {
            let previous = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |info| {
                restore();
                previous(info);
            }));
        });
        #[cfg(windows)]
        let snapshot = {
            use std::os::windows::io::AsRawHandle;
            let capture = |handle: isize| -> io::Result<_> {
                let mut flags = 0;
                // SAFETY: the standard handle is borrowed and flags is writable.
                if unsafe { winapi::um::consoleapi::GetConsoleMode(handle as _, &mut flags) } == 0 {
                    return Err(io::Error::new(
                        io::ErrorKind::Unsupported,
                        io::Error::last_os_error(),
                    ));
                }
                Ok((handle, flags))
            };
            [
                capture(io::stdin().as_raw_handle() as isize)?,
                capture(io::stdout().as_raw_handle() as isize)?,
            ]
        };
        if ACTIVE.swap(true, Ordering::SeqCst) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "A terminal screen is already open",
            ));
        }
        // Covers every partially completed setup, including raw mode failure.
        let guard = RestoreGuard;
        #[cfg(windows)]
        {
            *CONSOLE_MODES
                .lock()
                .map_err(|_| io::Error::other("Console state lock poisoned"))? = Some(snapshot);
        }
        enable_raw_mode()?;
        #[cfg(windows)]
        {
            use winapi::um::wincon::{
                ENABLE_PROCESSED_OUTPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, ENABLE_WINDOW_INPUT,
            };
            let [(input, _), (output, flags)] = snapshot;
            let mut raw_input = 0;
            // SAFETY: these are borrowed standard console handles.
            let input_ok = unsafe {
                winapi::um::consoleapi::GetConsoleMode(input as _, &mut raw_input) != 0
                    && winapi::um::consoleapi::SetConsoleMode(
                        input as _,
                        raw_input | ENABLE_WINDOW_INPUT,
                    ) != 0
            };
            // SAFETY: as above; the original flags are restored by the guard.
            let output_ok = unsafe {
                winapi::um::consoleapi::SetConsoleMode(
                    output as _,
                    flags | ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING,
                ) != 0
            };
            if !input_ok || !output_ok {
                return Err(io::Error::last_os_error());
            }
        }
        execute!(
            io::stdout(),
            EnterAlternateScreen,
            Hide,
            Clear(ClearType::All),
            MoveTo(0, 0)
        )?;
        let terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
        std::mem::forget(guard);
        Ok(Self { terminal, signals })
    }
    pub(crate) fn interrupted(&self) -> bool {
        self.signals.interrupted()
    }
    pub(crate) fn active(&self) -> bool {
        ACTIVE.load(Ordering::SeqCst)
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        restore();
    }
}
