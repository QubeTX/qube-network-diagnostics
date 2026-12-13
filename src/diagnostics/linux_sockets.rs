//! Views of one numeric Linux TCP/UDP socket table. Only the state column
//! describes a socket's state; process names are arbitrary text.
use super::{
    connection_states::ConnectionStates,
    connections::ConnectionEntry,
    listening_ports::{parse_addr_port, ListeningPort},
};

struct Socket<'a> {
    protocol: &'a str,
    state: &'a str,
    local: &'a str,
    peer: &'a str,
    line: &'a str,
}

impl<'a> Socket<'a> {
    fn parse(line: &'a str) -> Option<Self> {
        let mut columns = line.split_whitespace();
        let protocol = columns.next()?;
        if !matches!(protocol, "tcp" | "udp") {
            return None;
        }
        Some(Self {
            protocol,
            state: columns.next()?,
            local: columns.nth(2)?, // skip the two queue sizes
            peer: columns.next()?,
            line,
        })
    }

    fn listening(&self) -> bool {
        matches!(
            (self.protocol, self.state),
            ("tcp", "LISTEN") | ("udp", "UNCONN")
        )
    }

    fn owner(&self) -> (Option<u32>, Option<String>) {
        // The process column may be hidden, or contain a name with spaces.
        let Some((name, tail)) = self
            .line
            .split_once("users:((\"")
            .and_then(|(_, owners)| owners.split_once("\",pid="))
        else {
            return (None, None);
        };
        let pid = tail.split(',').next().and_then(|s| s.parse().ok());
        (pid, Some(name.to_owned()))
    }
}

pub(super) fn connections<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<ConnectionEntry> {
    lines
        .filter_map(Socket::parse)
        .filter(|row| !row.listening() && row.state != "UNCONN")
        .map(|row| {
            let (pid, process_name) = row.owner();
            ConnectionEntry {
                protocol: row.protocol.to_ascii_uppercase(),
                local_addr: row.local.to_owned(),
                remote_addr: row.peer.to_owned(),
                state: row.state.to_owned(),
                pid,
                process_name,
            }
        })
        .collect()
}

pub(super) fn listeners<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<ListeningPort> {
    lines
        .filter_map(Socket::parse)
        .filter(Socket::listening)
        .filter_map(|row| {
            let (address, port) = parse_addr_port(row.local)?;
            let (pid, process_name) = row.owner();
            Some(ListeningPort {
                protocol: row.protocol.to_ascii_uppercase(),
                address,
                port,
                pid,
                process_name,
            })
        })
        .collect()
}

pub(super) fn states<'a>(lines: impl Iterator<Item = &'a str>) -> ConnectionStates {
    let mut states = ConnectionStates::default();
    let mut time_wait = 0;
    for row in lines
        .filter_map(Socket::parse)
        .filter(|row| row.protocol == "tcp")
    {
        match row.state {
            "ESTAB" => states.established += 1,
            "TIME-WAIT" => time_wait += 1,
            "CLOSE-WAIT" => states.close_wait += 1,
            "FIN-WAIT-1" => states.fin_wait_1 += 1,
            "FIN-WAIT-2" => states.fin_wait_2 += 1,
            "SYN-SENT" => states.syn_sent += 1,
            "SYN-RECV" => states.syn_received += 1,
            "CLOSING" => states.closing += 1,
            "LAST-ACK" => states.last_ack += 1,
            "LISTEN" => states.listen += 1,
            _ => {}
        }
    }
    states.time_wait = Some(time_wait);
    states
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_a_table_without_confusing_udp_or_process_names_with_tcp_states() {
        let rows = [
            "tcp LISTEN 0 128 [::]:443 [::]:* users:((\"web worker\",pid=41,fd=5))",
            "udp UNCONN 0 0 127.0.0.1:53 0.0.0.0:*",
            "udp ESTAB 0 0 127.0.0.1:123 127.0.0.2:123",
            "tcp ESTAB 0 0 [::1]:50001 [::1]:443 users:((\"LISTEN\",pid=32,fd=7))",
            "tcp TIME-WAIT 0 0 127.0.0.1:50002 127.0.0.1:443",
            "tcp LISTEN incomplete",
        ];
        let ports = listeners(rows.into_iter());
        assert_eq!(ports.len(), 2);
        assert_eq!(ports[0].process_name.as_deref(), Some("web worker"));
        assert_eq!((ports[0].pid, ports[0].port), (Some(41), 443));
        assert_eq!((ports[1].pid, ports[1].port), (None, 53));
        let active = connections(rows.into_iter());
        assert_eq!(active.len(), 3);
        assert_eq!(active[1].remote_addr, "[::1]:443");
        assert_eq!(active[1].pid, Some(32));
        let counts = states(rows.into_iter());
        assert_eq!(
            (counts.established, counts.listen, counts.time_wait),
            (1, 1, Some(1))
        );
    }
}
