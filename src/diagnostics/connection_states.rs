use serde::Serialize;

use super::shared_cache::SharedCache;

#[derive(Debug, Clone, Default, Serialize)]
pub struct ConnectionStates {
    pub established: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_wait: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scope: Option<&'static str>,
    pub close_wait: u32,
    pub fin_wait_1: u32,
    pub fin_wait_2: u32,
    pub syn_sent: u32,
    pub syn_received: u32,
    pub closing: u32,
    pub last_ack: u32,
    pub listen: u32,
}

pub async fn collect_with_cache(cache: &SharedCache) -> Option<ConnectionStates> {
    if let Some(ref nc) = cache.netstat {
        #[cfg(target_os = "linux")]
        return Some(super::linux_sockets::states(
            nc.lines.iter().map(String::as_str),
        ));
        #[cfg(not(target_os = "linux"))]
        return Some(parse_connection_states(&nc.lines));
    }
    #[cfg(target_os = "macos")]
    if let Some(lines) = &cache.macos_lsof_tcp {
        return states_from_lsof(lines);
    }
    collect().await
}

#[cfg(any(target_os = "macos", test))]
fn states_from_lsof(lines: &[String]) -> Option<ConnectionStates> {
    // The same endpoint can be held by multiple processes. Count each visible
    // connection (or listening address) once within its address family.
    let mut seen = std::collections::HashSet::new();
    let mut observations = Vec::new();
    for entry in super::connections::parse_macos_lsof_connections(lines) {
        if !entry.state.is_empty()
            && seen.insert((entry.protocol, entry.local_addr, entry.remote_addr))
        {
            observations.push(entry.state);
        }
    }
    if observations.is_empty() {
        return None;
    }
    let mut states = parse_connection_states(&observations);
    states.scope = Some("process_visible_endpoints");
    // TIME_WAIT belongs to the kernel after the process closes its descriptor.
    states.time_wait = None;
    Some(states)
}

fn parse_connection_states(lines: &[String]) -> ConnectionStates {
    let mut time_wait = 0;
    let mut states = ConnectionStates {
        established: 0,
        time_wait: None,
        scope: None,
        close_wait: 0,
        fin_wait_1: 0,
        fin_wait_2: 0,
        syn_sent: 0,
        syn_received: 0,
        closing: 0,
        last_ack: 0,
        listen: 0,
    };

    for line in lines {
        let line = line.trim().to_uppercase();
        if line.contains("ESTABLISHED") {
            states.established += 1;
        } else if line.contains("TIME_WAIT") {
            time_wait += 1;
        } else if line.contains("CLOSE_WAIT") {
            states.close_wait += 1;
        } else if line.contains("FIN_WAIT_1") || line.contains("FIN_WAIT1") {
            states.fin_wait_1 += 1;
        } else if line.contains("FIN_WAIT_2") || line.contains("FIN_WAIT2") {
            states.fin_wait_2 += 1;
        } else if line.contains("SYN_SENT") {
            states.syn_sent += 1;
        } else if line.contains("SYN_RECV")
            || line.contains("SYN_RECEIVED")
            || line.contains("SYN_RCVD")
        {
            states.syn_received += 1;
        } else if line.contains("CLOSING") {
            states.closing += 1;
        } else if line.contains("LAST_ACK") {
            states.last_ack += 1;
        } else if line.contains("LISTEN") || line.contains("LISTENING") {
            states.listen += 1;
        }
    }

    states.time_wait = Some(time_wait);
    states
}

pub async fn collect() -> Option<ConnectionStates> {
    #[cfg(target_os = "macos")]
    {
        if let Some(table) = super::shared_cache::fetch_netstat().await {
            return Some(parse_connection_states(&table.lines));
        }
        super::shared_cache::fetch_macos_lsof_tcp_lines()
            .await
            .and_then(|lines| states_from_lsof(&lines))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let mut cmd = crate::platform::system_command("netstat");
        cmd.args(["-an"]);
        let output = super::util::run_with_timeout(cmd, super::util::QUICK).await?;
        if !output.status.success() {
            return None;
        }
        let lines = String::from_utf8_lossy(&output.stdout)
            .lines()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        Some(parse_connection_states(&lines))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_visible_endpoints_exclude_kernel_only_states_and_shared_descriptors() {
        let lines = [
            "p1",
            "f3",
            "tIPv4",
            "n*:8080",
            "TST=LISTEN",
            "p2",
            "f4",
            "tIPv4",
            "n*:8080",
            "TST=LISTEN",
            "f6",
            "tIPv4",
            "n127.0.0.1:8080->127.0.0.1:49312",
            "TST=SYN_RCVD",
        ]
        .map(str::to_string);
        let states = states_from_lsof(&lines).unwrap();
        assert_eq!(states.listen, 1);
        assert_eq!(states.syn_received, 1);
        assert_eq!(states.scope, Some("process_visible_endpoints"));
        assert!(serde_json::to_value(states)
            .unwrap()
            .get("time_wait")
            .is_none());
        assert!(states_from_lsof(&[]).is_none());
        assert_eq!(parse_connection_states(&[]).time_wait, Some(0));
    }
}
