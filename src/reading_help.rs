//! Offline interpretation guides shared by the CLI and the technician workspace.
use serde::Serialize;

#[derive(Serialize)]
pub struct Guide {
    pub topic: &'static str,
    pub title: &'static str,
    pub entries: &'static [(&'static str, &'static str)],
    #[serde(skip)]
    sections: &'static [&'static str],
}

static GUIDES: &[Guide] = &[
    Guide {
        topic: "overview", title: "Reading the report", sections: &[],
        entries: &[
            ("Scope", "The eight core checks determine the exit code. Technician sections provide observations from the operating system and from probes made during this scan."),
            ("Status", "OK, WARN and FAIL describe the specific check. SKIP records an unavailable or skipped measurement. A deadline can also produce an incomplete report; an unfinished check does not establish that the network failed."),
            ("Timing", "A DNS cache entry, interface counter or open socket is a snapshot of existing OS state. A ping, DNS lookup or TCP connection is a probe performed for this report."),
            ("First comparison", "Start with the first affected layer: local link, gateway, name resolution, then remote service. A working gateway with failing DNS points to a different problem than a missing local address."),
        ],
    },
    Guide {
        topic: "connection", title: "Adapters, addresses and local links",
        sections: &["adapters", "interfaces", "wifi", "dhcp_info", "adapter_hw_stats", "traffic_counters", "arp_table", "arp_health"],
        entries: &[
            ("Adapters and interfaces", "An adapter is a physical or virtual network device. An interface carries addresses and routes. A computer can have several configured interfaces while only one carries a given connection."),
            ("Addresses and DHCP", "IPv4 and IPv6 can coexist on the same interface. A link-local address serves the local segment. DHCP supplies leased settings on networks that use it; statically configured interfaces need no lease."),
            ("Wi-Fi and link speed", "Wi-Fi signal and negotiated link rate describe the radio link to the access point. Application throughput also depends on contention, overhead and the path beyond that link."),
            ("Counters and neighbors", "Byte, error and discard counters usually accumulate while an interface is running. Compare two observations on the same interface to see whether they are increasing. ARP maps nearby IPv4 addresses to link-layer addresses; a cached neighbor alone does not prove current reachability."),
        ],
    },
    Guide {
        topic: "routing", title: "Gateway, routes and public addresses",
        sections: &["gateway", "routing_table", "route_path", "public_ip", "nat_analysis", "ipv6_info", "vpn_info", "mtu_info", "path_mtu"],
        entries: &[
            ("Gateway and route", "The default gateway forwards traffic without a more specific route. Compare its address and interface with the destination route, especially when a VPN or multiple adapters are active."),
            ("Public IP and NAT", "The public lookup reports the address seen by the remote service. A difference from local addresses can reflect NAT, a VPN or a proxy. Provider and location fields describe the lookup service’s estimate for that address."),
            ("Hops", "A router may forward traffic while declining to answer traceroute. A silent intermediate hop matters more when later hops and the destination are also unreachable."),
            ("MTU", "Interface MTU is a local limit in bytes. A path MTU probe estimates what a particular destination path can carry. Tunnels add overhead; a blocked probe can leave the estimate unavailable."),
        ],
    },
    Guide {
        topic: "ping", title: "Ping, jitter and packet loss", sections: &["latency", "packet_loss"],
        entries: &[
            ("Round-trip time (RTT)", "Ping times an ICMP echo request and its reply in milliseconds. ND-300 probes Cloudflare, Google DNS and OpenDNS. The summary averages the per-host means for hosts with replies, giving each measured host equal weight."),
            ("Coverage", "The host count tells you how many destinations replied. The RTT describes those responders. An incomplete probe can retain a measured RTT, while loss needs reliable packet accounting."),
            ("Jitter", "ND-300 takes the average absolute difference between consecutive reply times for each host. A low average RTT with high jitter can still make calls or remote sessions feel uneven."),
            ("Loss and filtering", "Loss is the fraction of sent probes that received no echo reply. A firewall or host can deprioritize ICMP. Compare repeated measurements with DNS and TCP results before attributing loss to a broken link."),
        ],
    },
    Guide {
        topic: "dns", title: "DNS resolution, cache and validation", sections: &["dns", "dns_benchmark", "dns_cache", "reverse_dns"],
        entries: &[
            ("Resolver and lookup", "Configured resolvers are the servers selected by the system. The domain probes measure whether the OS resolves names and how long those lookups take. A configured address alone does not verify a server answered."),
            ("Multiple answers", "A domain can return several IPv4 or IPv6 addresses for redundancy or load distribution. Compare success across several domains. A warm local cache can shorten lookup time."),
            ("Cache and reverse DNS", "The DNS cache contains earlier answers retained by the OS until their time-to-live expires. A reverse lookup requests a name for an address; many working addresses have no reverse record."),
            ("DNSSEC", "A validating resolver should accept a valid signed control and reject a deliberately broken signed name. If the control also fails, the result cannot establish whether validation is working."),
        ],
    },
    Guide {
        topic: "ports", title: "TCP ports, sockets and firewalls", sections: &["ports", "active_connections", "listening_ports", "connection_states", "protocol_stats", "firewall_info"],
        entries: &[
            ("Outbound test", "ND-300 attempts TCP connections to selected remote services. Open means a connection succeeded to at least one test endpoint. The elapsed time measures the TCP connection, excluding DNS resolution."),
            ("Blocked or untested", "A failed connection can reflect remote policy, routing or filtering along the path. An unresolved hostname can prevent the test entirely. A TCP DNS-port result describes TCP, even though many DNS queries use UDP."),
            ("Listeners and established sockets", "A listening socket accepts incoming connections on a local address. An established socket has connected to a peer. Loopback listeners serve the local machine; external reachability also depends on interface, routing and firewall policy."),
            ("Connection states", "TIME_WAIT is a normal phase after a TCP connection closes. Protocol counters accumulate over time. Interpret unusually high counts alongside changes between scans and the application’s symptoms."),
        ],
    },
    Guide {
        topic: "speed", title: "Throughput and latency under load", sections: &["speed", "bufferbloat"],
        entries: &[
            ("Throughput", "Download and upload rates are application payload in megabits per second on the tested paths. Compare the same device, interface and provider under similar background traffic."),
            ("Idle and loaded latency", "The speed test’s HTTP timing includes an application request. The core ping uses ICMP. During transfers, compare loaded latency with the idle baseline from the same test and path."),
            ("Bufferbloat", "A queue can build when a busy link receives traffic faster than it can send it. A rise in latency under verified upload or download load helps identify that behavior. The grade needs valid measurements in both directions."),
            ("Coverage", "A sustained result summarizes qualifying transfer intervals. A repeatable ceiling requires supporting intervals. A time or byte limit can leave a direction unmeasured. The --fast diagnostic still measures ICMP ping while skipping the speed test."),
        ],
    },
    Guide {
        topic: "services", title: "Proxy, portal, TLS and clock", sections: &["proxy_config", "captive_portal", "tls_inspection", "clock_sync"],
        entries: &[
            ("Proxy and portal", "A proxy can change the route an application uses. A captive portal can redirect an expected response to a sign-in page. Compare the observed endpoint and response with other connectivity checks."),
            ("TLS", "Certificate subject, issuer and validity dates describe the certificate observed along the tested path. An enterprise proxy can present an organization-issued certificate. Check local policy and trust configuration when interpreting the result."),
            ("Clock", "NTP compares the local clock with a time source. Clock error can invalidate otherwise legitimate certificates. An unanswered NTP query can also reflect filtering of UDP traffic."),
        ],
    },
];

fn lookup(topic: &str) -> Option<&'static Guide> {
    let key = topic.trim().to_ascii_lowercase().replace('-', "_");
    GUIDES
        .iter()
        .find(|guide| guide.topic == key || guide.sections.contains(&key.as_str()))
}

pub fn for_section(key: &str) -> &'static Guide {
    lookup(key).unwrap_or(&GUIDES[0])
}

pub fn print_guide(topic: Option<&str>, json: bool) -> i32 {
    if let Some(topic) = topic {
        let Some(guide) = lookup(topic) else {
            eprintln!("Unknown topic. Run 'nd300 explain' to list the available guides.");
            return 2;
        };
        if json {
            println!(
                "{}",
                serde_json::to_string_pretty(guide).expect("static reading guide")
            );
        } else {
            println!("{}", guide.title);
            for (label, text) in guide.entries {
                println!("\n{label}\n{text}");
            }
        }
    } else if json {
        println!(
            "{}",
            serde_json::to_string_pretty(GUIDES).expect("static reading guides")
        );
    } else {
        println!("ND-300 reading guides\n");
        for guide in GUIDES {
            println!("  {:<12} {}", guide.topic, guide.title);
        }
        println!("\nOpen a guide with nd300 explain <topic>.");
    }
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::live::{CORE_KEYS, TECH_KEYS};

    #[test]
    fn every_section_has_an_explicit_offline_guide() {
        for key in CORE_KEYS.iter().chain(TECH_KEYS) {
            assert!(lookup(key).is_some(), "no guide for {key}");
        }
        assert_eq!(for_section("packet-loss").topic, "ping");
        assert!(lookup("not-a-topic").is_none());
    }
}
