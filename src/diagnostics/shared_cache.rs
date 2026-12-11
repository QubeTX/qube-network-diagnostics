use std::collections::HashMap;

/// Pre-fetched data shared across technician-mode diagnostic modules.
/// Built once before `tokio::join!` and passed by reference into each
/// module's `collect_with_cache()` to avoid duplicate subprocess calls.
pub struct SharedCache {
    pub netstat: Option<NetstatCache>,
    /// Machine-readable `lsof` TCP records used on macOS when Darwin's
    /// fixed-width `netstat` output truncates long IPv6 endpoints. Always
    /// `None` on other platforms.
    pub macos_lsof_tcp: Option<Vec<String>>,
    pub ipconfig: Option<IpconfigCache>,
    pub sysinfo_networks: Option<std::sync::Arc<sysinfo::Networks>>,
    pub gateway_ip: Option<String>,
}

/// Parsed `netstat -ano` output plus PID-to-process-name map.
pub struct NetstatCache {
    pub lines: Vec<String>,
    pub process_map: HashMap<u32, String>,
}

/// `ipconfig /all` output stored as raw text.
pub struct IpconfigCache {
    pub raw: String,
}

impl SharedCache {
    /// Run all pre-fetches concurrently. Each field is `None` on failure
    /// so consumers can fall back to their own subprocess call.
    pub async fn build_for_tech_mode() -> Self {
        let snapshot = super::topology::TopologySnapshot::new();
        Self::from_snapshot(snapshot.native().await).await
    }

    pub(super) async fn from_snapshot(native: &super::topology::Native) -> Self {
        let (netstat, macos_lsof_tcp, ipconfig) = tokio::join!(
            fetch_netstat(),
            fetch_macos_lsof_tcp_lines(),
            fetch_ipconfig(),
        );

        Self {
            netstat,
            macos_lsof_tcp,
            ipconfig,
            sysinfo_networks: native.networks.clone(),
            gateway_ip: native.gateway(),
        }
    }
}

/// Darwin 25/macOS 26 still truncates long IPv6 addresses in `netstat` even
/// with `-W`. `lsof` field output is stable, machine-readable, and retains the
/// complete bracketed endpoints. The shared diagnostic timeout kills and
/// reaps `lsof` if the kernel query stalls.
#[cfg(target_os = "macos")]
pub(super) async fn fetch_macos_lsof_tcp_lines() -> Option<Vec<String>> {
    let mut cmd = tokio::process::Command::new("/usr/sbin/lsof");
    cmd.args(["-nP", "-iTCP", "-FpcPntT"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;
    if !output.status.success() {
        return None;
    }

    let lines: Vec<String> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::to_string)
        .collect();
    (!lines.is_empty()).then_some(lines)
}

#[cfg(not(target_os = "macos"))]
async fn fetch_macos_lsof_tcp_lines() -> Option<Vec<String>> {
    None
}

// ── Netstat ────────────────────────────────────────────────────────────────

#[cfg(windows)]
async fn fetch_netstat() -> Option<NetstatCache> {
    use sysinfo::System;

    let mut cmd = crate::platform::system_command("netstat");
    cmd.args(["-ano"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;

    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    // Build PID->process-name map from a single sysinfo refresh
    let process_map = tokio::task::spawn_blocking(|| {
        let mut sys = System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        let mut map = HashMap::new();
        for (pid, process) in sys.processes() {
            map.insert(pid.as_u32(), process.name().to_string_lossy().to_string());
        }
        map
    })
    .await
    .unwrap_or_default();

    Some(NetstatCache { lines, process_map })
}

/// Darwin sometimes returns success and no bytes when a process cannot see the
/// TCP table. Only a table with a real header can establish zero sockets.
#[cfg(any(target_os = "macos", test))]
pub(super) fn macos_tcp_table(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("Proto ")
            && line.contains("Local Address")
            && line.contains("Foreign Address")
    })
}

#[cfg(target_os = "macos")]
pub(super) async fn fetch_netstat() -> Option<NetstatCache> {
    let mut cmd = crate::platform::system_command("netstat");
    // `-W` is still useful for Darwin's other wide columns. Long IPv6
    // endpoints remain fixed-width on macOS 26, so `connections` prefers the
    // bounded lsof field cache above when it is available.
    cmd.args(["-anW", "-p", "tcp"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;

    let text = String::from_utf8_lossy(&output.stdout);
    if !output.status.success() || !macos_tcp_table(&text) {
        return None;
    }
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    Some(NetstatCache {
        lines,
        process_map: HashMap::new(),
    })
}

#[cfg(target_os = "linux")]
async fn fetch_netstat() -> Option<NetstatCache> {
    // Linux modules use `ss` and `netstat -an`, not `netstat -ano`.
    // We still fetch `netstat -an` for connection_states.
    let mut cmd = crate::platform::system_command("netstat");
    cmd.args(["-an"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;

    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<String> = text.lines().map(|l| l.to_string()).collect();

    Some(NetstatCache {
        lines,
        process_map: HashMap::new(),
    })
}

// ── Ipconfig ───────────────────────────────────────────────────────────────

#[cfg(windows)]
async fn fetch_ipconfig() -> Option<IpconfigCache> {
    let mut cmd = crate::platform::system_command("ipconfig");
    cmd.args(["/all"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;

    let raw = String::from_utf8_lossy(&output.stdout).to_string();
    Some(IpconfigCache { raw })
}

#[cfg(not(windows))]
async fn fetch_ipconfig() -> Option<IpconfigCache> {
    // ipconfig /all is Windows-only; other platforms don't use it
    None
}
