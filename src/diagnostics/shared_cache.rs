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

/// Socket table lines (ss on Linux, netstat elsewhere) and Windows process names.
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
pub(super) async fn fetch_netstat() -> Option<NetstatCache> {
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

    let mut cmd = crate::platform::system_command("netstat");
    cmd.args(["-ano"]);
    let output = super::topology::observe(cmd, super::util::QUICK).await?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    // Only socket owners need a name. Do not query CPU, disk, memory or
    // executable paths for every process on the workstation.
    let mut owners: Vec<_> = lines
        .iter()
        .filter_map(|line| line.split_whitespace().next_back()?.parse::<u32>().ok())
        .map(Pid::from_u32)
        .collect();
    owners.sort_unstable();
    owners.dedup();
    let process_map = tokio::task::spawn_blocking(move || {
        let mut sys = System::new();
        sys.refresh_processes_specifics(
            ProcessesToUpdate::Some(&owners),
            false,
            ProcessRefreshKind::new(),
        );
        sys.processes()
            .iter()
            .map(|(pid, process)| (pid.as_u32(), process.name().to_string_lossy().into_owned()))
            .collect()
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
    // One numeric TCP/UDP table covers connected sockets, listeners and
    // kernel TCP states. If unavailable, retain the narrower standalone probes.
    let mut cmd = crate::platform::system_command("ss");
    cmd.arg("-tuanp");
    let output = super::topology::observe(cmd, super::util::QUICK).await?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    if !text.lines().next()?.starts_with("Netid") {
        return None;
    }
    Some(NetstatCache {
        lines: text.lines().skip(1).map(str::to_owned).collect(),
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

#[cfg(all(test, any(windows, target_os = "linux")))]
mod tests {
    use super::*;
    use crate::diagnostics::{connection_states, connections, listening_ports};
    use std::net::{TcpListener, TcpStream};

    #[tokio::test]
    async fn one_native_table_reports_the_loopback_owner_and_connection() {
        // Minimal Linux images may omit iproute2. The native Linux CI runner
        // must exercise the actual command, as must Windows with netstat.
        #[cfg(target_os = "linux")]
        if !std::path::Path::new(crate::platform::system_command("ss").as_std().get_program())
            .is_file()
        {
            assert!(
                std::env::var_os("GITHUB_ACTIONS").is_none(),
                "CI requires ss"
            );
            return;
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = TcpStream::connect(address).unwrap();
        let (_server, _) = listener.accept().unwrap();
        let cache = SharedCache {
            netstat: Some(fetch_netstat().await.expect("native socket table")),
            macos_lsof_tcp: None,
            ipconfig: None,
            sysinfo_networks: None,
            gateway_ip: None,
        };
        let ports = listening_ports::collect_with_cache(&cache).await.unwrap();
        assert!(ports.iter().any(|p| p.port == address.port()
            && p.pid == Some(std::process::id())
            && p.process_name.as_deref().is_some_and(|s| !s.is_empty())));
        let active = connections::collect_with_cache(&cache).await.unwrap();
        let local = client.local_addr().unwrap().to_string();
        assert!(active
            .iter()
            .any(|c| c.local_addr == local && c.remote_addr == address.to_string()));
        let states = connection_states::collect_with_cache(&cache).await.unwrap();
        assert!(states.established >= 2 && states.listen >= 1);
    }
}
