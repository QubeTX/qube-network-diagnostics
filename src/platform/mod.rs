// Platform abstraction layer
// Individual diagnostics handle their own platform-specific code via #[cfg] attributes.
// This module provides shared utilities for platform detection and common operations.

mod command;
#[cfg(unix)]
pub mod invoking_user;
pub(crate) use command::system_command;
#[cfg(windows)]
pub(crate) use command::system_std_command;

/// Wait for any supported operator/process-manager interruption. Unix service
/// managers commonly use SIGTERM, and terminal/session loss can deliver
/// SIGHUP. Return to the caller to run its normal cleanup.
pub async fn interrupt_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};

        let term = signal(SignalKind::terminate());
        let hup = signal(SignalKind::hangup());
        match (term, hup) {
            (Ok(mut term), Ok(mut hup)) => {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {},
                    _ = term.recv() => {},
                    _ = hup.recv() => {},
                }
            }
            _ => {
                let _ = tokio::signal::ctrl_c().await;
            }
        }
    }

    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

pub fn platform_name() -> &'static str {
    #[cfg(windows)]
    {
        "Windows"
    }

    #[cfg(target_os = "macos")]
    {
        "macOS"
    }

    #[cfg(target_os = "linux")]
    {
        "Linux"
    }

    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        "Unknown"
    }
}

pub fn is_elevated() -> bool {
    #[cfg(windows)]
    {
        is_elevated_windows()
    }

    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }
}

#[cfg(windows)]
fn is_elevated_windows() -> bool {
    // Check if running as administrator
    match system_std_command("net").args(["session"]).output() {
        Ok(output) => output.status.success(),
        Err(_) => false,
    }
}
