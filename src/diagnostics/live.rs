//! Scan observations delivered to the interactive renderer. Plain and JSON
//! runs share the same collector and avoid serializing intermediate results.
use super::DiagnosticResult;
use serde::Serialize;
use std::sync::Mutex;
use tokio::sync::mpsc::UnboundedSender;

pub const CORE_KEYS: &[&str] = &[
    "adapters",
    "interfaces",
    "gateway",
    "dns",
    "public_ip",
    "latency",
    "speed",
    "ports",
];
pub const TECH_KEYS: &[&str] = &[
    "arp_table",
    "routing_table",
    "active_connections",
    "listening_ports",
    "dhcp_info",
    "protocol_stats",
    "adapter_hw_stats",
    "proxy_config",
    "vpn_info",
    "firewall_info",
    "dns_cache",
    "ipv6_info",
    "mtu_info",
    "connection_states",
    "reverse_dns",
    "tls_inspection",
    "traffic_counters",
    "wifi",
    "dns_benchmark",
    "captive_portal",
    "clock_sync",
    "route_path",
    "packet_loss",
    "path_mtu",
    "nat_analysis",
    "arp_health",
    "bufferbloat",
];

pub struct SectionEvent {
    pub key: &'static str,
    pub status: Option<DiagnosticResult>,
    pub value: serde_json::Value,
}

pub(super) struct Progress {
    pub sender: Option<UnboundedSender<SectionEvent>>,
    completed: Mutex<Vec<&'static str>>,
    interrupted: Mutex<Vec<&'static str>>,
}

impl Progress {
    pub fn new(sender: Option<UnboundedSender<SectionEvent>>) -> Self {
        Self {
            sender,
            completed: Mutex::default(),
            interrupted: Mutex::default(),
        }
    }

    pub fn publish<T: Serialize>(
        &self,
        key: &'static str,
        status: Option<&DiagnosticResult>,
        value: &T,
    ) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(SectionEvent {
                key,
                status: status.cloned(),
                value: serde_json::to_value(value).unwrap_or_default(),
            });
        }
    }

    pub fn finish_deep<T: Serialize>(&self, key: &'static str, value: &Option<T>) {
        self.completed.lock().unwrap().push(key);
        self.publish(key, None, value);
    }

    pub fn interrupt(&self, key: &'static str) {
        self.interrupted.lock().unwrap().push(key);
    }

    pub fn unfinished(&self) -> Vec<&'static str> {
        let completed = self.completed.lock().unwrap();
        TECH_KEYS
            .iter()
            .copied()
            .filter(|key| !completed.contains(key))
            .collect()
    }

    pub fn interruptions(&self) -> Vec<&'static str> {
        self.interrupted.lock().unwrap().clone()
    }
}
