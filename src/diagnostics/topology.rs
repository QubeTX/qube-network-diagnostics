//! A run owns its interface inventory and the raw topology observations used
//! by OS-specific parsers. Concurrent readers share a single observation,
//! including a failed observation. Standalone checks still work independently.
use std::{future::Future, process::Output, sync::Arc, time::Duration};
use tokio::{
    process::Command,
    sync::{watch, OnceCell},
};

use super::util;

#[derive(Default)]
pub(super) struct Native {
    pub networks: Option<Arc<sysinfo::Networks>>,
    pub interfaces: Vec<default_net::Interface>,
    pub default_interface: Option<default_net::Interface>,
    paths: Paths,
}

impl Native {
    pub fn gateway(&self) -> Option<String> {
        self.default_interface
            .as_ref()?
            .gateway
            .as_ref()
            .map(|g| g.ip_addr.to_string())
    }
}

type Observation = (&'static str, &'static [&'static str]);
#[cfg(windows)]
const COMMANDS: &[Observation] = &[
    ("ipconfig", &["/all"]),
    ("route", &["print", "-4"]),
    ("netsh", &["wlan", "show", "interfaces"]),
    ("netsh", &["interface", "ipv4", "show", "subinterfaces"]),
];
#[cfg(target_os = "macos")]
const COMMANDS: &[Observation] = &[
    ("networksetup", &["-listallhardwareports"]),
    ("scutil", &["--nwi"]),
    ("ifconfig", &[]),
    ("netstat", &["-rn", "-f", "inet"]),
    ("netstat", &["-rn", "-f", "inet6"]),
    ("scutil", &["--nc", "list"]),
];
#[cfg(target_os = "linux")]
const COMMANDS: &[Observation] = &[
    ("ip", &["route", "show"]),
    ("ip", &["link", "show"]),
    (
        "nmcli",
        &[
            "-t",
            "-f",
            "TYPE,NAME,DEVICE",
            "connection",
            "show",
            "--active",
        ],
    ),
    ("wg", &["show", "interfaces"]),
    ("ip", &["-6", "addr", "show"]),
    ("iwgetid", &["-r"]),
    ("iwgetid", &["--freq", "-r"]),
    (
        "nmcli",
        &[
            "-t",
            "-f",
            "ACTIVE,SSID,BSSID,SIGNAL,CHAN,FREQ,RATE,SECURITY",
            "dev",
            "wifi",
        ],
    ),
];

pub(super) struct TopologySnapshot {
    pub timestamp: String,
    native: OnceCell<Native>,
    pub path_changed: watch::Sender<bool>,
    outputs: Vec<OnceCell<Option<Output>>>,
}

tokio::task_local! { static CURRENT: Arc<TopologySnapshot>; }

impl TopologySnapshot {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            timestamp: chrono::Local::now().to_rfc3339(),
            native: OnceCell::new(),
            path_changed: watch::channel(false).0,
            outputs: COMMANDS.iter().map(|_| OnceCell::new()).collect(),
        })
    }

    #[cfg(target_os = "linux")]
    pub fn for_current_run() -> Arc<Self> {
        CURRENT.try_with(Arc::clone).unwrap_or_else(|_| Self::new())
    }

    pub async fn native(&self) -> &Native {
        self.native
            .get_or_init(|| async {
                let mut native = tokio::task::spawn_blocking(|| {
                    let interfaces = default_net::get_interfaces();
                    let (default_interface, paths) = select_paths(&interfaces);
                    let default_interface = default_interface.cloned();
                    Native {
                        networks: Some(Arc::new(sysinfo::Networks::new_with_refreshed_list())),
                        interfaces,
                        default_interface,
                        paths,
                    }
                })
                .await
                .unwrap_or_default();
                native.paths.read_ipv6_gateway().await;
                native
            })
            .await
    }

    pub async fn prime(&self) {
        futures_util::future::join_all(COMMANDS.iter().enumerate().map(
            |(i, (name, args))| async move {
                self.outputs[i]
                    .get_or_init(|| async {
                        let mut cmd = crate::platform::system_command(name);
                        cmd.args(*args);
                        util::run_with_timeout(cmd, util::QUICK).await
                    })
                    .await;
            },
        ))
        .await;
    }

    pub async fn scope<T>(self: Arc<Self>, action: impl Future<Output = T>) -> T {
        CURRENT.scope(self, action).await
    }
}

/// Only the fixed list above participates. Other diagnostic-specific queries
/// (for example an individual DHCP lease) keep their normal budgets.
pub(super) async fn observe(cmd: Command, budget: Duration) -> Option<Output> {
    let command = cmd.as_std();
    let program = std::path::Path::new(command.get_program()).file_stem();
    let key = COMMANDS.iter().position(|(name, args)| {
        program.is_some_and(|p| p.eq_ignore_ascii_case(name))
            && command.get_args().eq(args.iter().map(std::ffi::OsStr::new))
    });
    if let (Some(i), Ok(snapshot)) = (key, CURRENT.try_with(Arc::clone)) {
        snapshot.outputs[i]
            .get_or_init(|| util::run_with_timeout(cmd, budget))
            .await
            .clone()
    } else {
        util::run_with_timeout(cmd, budget).await
    }
}

#[derive(Debug, PartialEq, Eq)]
struct PathIdentity {
    interface_index: u32,
    interface_name: String,
    gateway: Option<std::net::IpAddr>,
    addresses: Vec<std::net::IpAddr>,
}

impl PathIdentity {
    fn from_interface(iface: &default_net::Interface) -> Self {
        let mut addresses: Vec<_> = iface
            .ipv4
            .iter()
            .map(|ip| ip.addr.into())
            .chain(iface.ipv6.iter().map(|ip| ip.addr.into()))
            .collect();
        addresses.sort();
        Self {
            interface_index: iface.index,
            interface_name: iface.name.clone(),
            gateway: iface.gateway.as_ref().map(|g| g.ip_addr),
            addresses,
        }
    }
}

// A UDP connect selects a source address through the OS routing table without
// sending packets. Select both families so an IPv6-only uplink or VPN change
// is visible even when the IPv4 route is unchanged.
#[derive(Default, Debug, PartialEq, Eq)]
struct Paths {
    v4: Option<PathIdentity>,
    v6: Option<PathIdentity>,
}

fn matching_interface(
    interfaces: &[default_net::Interface],
    local: std::net::IpAddr,
) -> Option<&default_net::Interface> {
    interfaces.iter().find(|iface| match local {
        std::net::IpAddr::V4(ip) => iface.ipv4.iter().any(|net| net.addr == ip),
        std::net::IpAddr::V6(ip) => iface.ipv6.iter().any(|net| net.addr == ip),
    })
}

fn select_paths(interfaces: &[default_net::Interface]) -> (Option<&default_net::Interface>, Paths) {
    let v4 = default_net::interface::get_local_ipaddr()
        .and_then(|ip| matching_interface(interfaces, ip));
    let v6 = std::net::UdpSocket::bind("[::]:0").ok().and_then(|socket| {
        socket.connect("[2606:4700:4700::1111]:53").ok()?;
        matching_interface(interfaces, socket.local_addr().ok()?.ip())
    });
    (
        v4.or(v6),
        Paths {
            v4: v4.map(PathIdentity::from_interface),
            v6: v6.map(PathIdentity::from_interface),
        },
    )
}

impl Paths {
    async fn read_ipv6_gateway(&mut self) {
        let Some(route) = &mut self.v6 else { return };
        // default-net supplies IPv4 gateway data on dual-stack interfaces.
        // Read the IPv6 next hop without confusing it with the IPv4 router.
        #[cfg(windows)]
        let (program, args): (_, &[&str]) = ("route", &["print", "-6"]);
        #[cfg(target_os = "macos")]
        let (program, args): (_, &[&str]) =
            ("route", &["-n", "get", "-inet6", "2606:4700:4700::1111"]);
        #[cfg(target_os = "linux")]
        let (program, args): (_, &[&str]) = ("ip", &["-6", "route", "get", "2606:4700:4700::1111"]);
        let mut command = crate::platform::system_command(program);
        command.args(args);
        route.gateway = util::run_with_timeout(command, util::QUICK)
            .await
            .filter(|out| out.status.success())
            .and_then(|out| {
                ipv6_gateway(&String::from_utf8_lossy(&out.stdout), route.interface_index)
            })
            .map(std::net::IpAddr::V6);
    }
}

fn ipv6_gateway(table: &str, index: u32) -> Option<std::net::Ipv6Addr> {
    let mut best = None;
    for line in table.lines() {
        let fields: Vec<_> = line.split_whitespace().collect();
        // macOS route get, Linux ip route get, and Windows route print -6.
        let (metric, gateway) = match fields.as_slice() {
            ["gateway:", hop] => (0, *hop),
            [row_index, metric, "::/0", hop] if row_index.parse() == Ok(index) => {
                let Ok(metric) = metric.parse::<u32>() else {
                    continue;
                };
                (metric, *hop)
            }
            _ => {
                let Some(via) = fields.windows(2).find(|pair| pair[0] == "via") else {
                    continue;
                };
                (0, via[1])
            }
        };
        let Some(hop) = gateway.split('%').next().and_then(|ip| ip.parse().ok()) else {
            continue;
        };
        if best.is_none_or(|(cost, _)| metric < cost) {
            best = Some((metric, hop));
        }
    }
    best.map(|(_, hop)| hop)
}

async fn current_path() -> Result<Paths, tokio::task::JoinError> {
    let mut paths =
        tokio::task::spawn_blocking(|| select_paths(&default_net::get_interfaces()).1).await?;
    paths.read_ipv6_gateway().await;
    Ok(paths)
}

/// A change invalidates later comparisons with this snapshot. Keep watching
/// on the same task as collection so dropping the scan stops the monitor.
pub(super) async fn watch_path(snapshot: &TopologySnapshot) {
    let baseline = &snapshot.native().await.paths;
    loop {
        tokio::time::sleep(Duration::from_secs(2)).await;
        let Ok(current) = current_path().await else {
            continue;
        };
        if &current != baseline {
            snapshot.path_changed.send_replace(true);
            return;
        }
    }
}

pub(super) async fn while_stable<T>(
    path: &watch::Receiver<bool>,
    operation: impl Future<Output = T>,
) -> Option<T> {
    let mut changed = path.clone();
    tokio::select! {
        biased;
        _ = changed.wait_for(|v| *v) => None,
        value = operation => Some(value),
    }
}

/// Check once more at the boundary of a timed measurement. This covers route
/// changes between the last periodic observation and the final sample.
pub(super) async fn finish_on_same_path<T>(value: T) -> Option<T> {
    let Ok(snapshot) = CURRENT.try_with(Arc::clone) else {
        return Some(value);
    };
    let expected = &snapshot.native().await.paths;
    if *snapshot.path_changed.borrow() {
        return None;
    }
    if &current_path().await.ok()? != expected {
        snapshot.path_changed.send_replace(true);
        return None;
    }
    let stable = !*snapshot.path_changed.borrow();
    stable.then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ipv6_gateway_from_each_native_route_format() {
        let hop = "fe80::1".parse().unwrap();
        for output in [
            "  gateway: fe80::1%en0",
            "2606::1 via fe80::1 dev eth0 src 2001:db8::2",
            "7 20 ::/0 fe80::7\n2 200 ::/0 fe80::2\n2 50 ::/0 fe80::1",
        ] {
            assert_eq!(ipv6_gateway(output, 2), Some(hop));
        }
        assert_eq!(ipv6_gateway("2 20 ::/0 On-link", 2), None);
    }

    #[tokio::test]
    async fn change_stops_in_flight_measurement_and_rejects_later_samples() {
        let (changed, path) = watch::channel(false);
        let (started, ready) = tokio::sync::oneshot::channel();
        let pending = while_stable(&path, async {
            started.send(()).unwrap();
            std::future::pending::<u32>().await
        });
        let change = async {
            ready.await.unwrap();
            changed.send_replace(true);
        };
        let (result, ()) = tokio::join!(pending, change);
        assert_eq!(result, None);
        assert_eq!(while_stable(&path, async { 12 }).await, None);
    }

    #[tokio::test]
    async fn two_readers_use_one_immutable_command_observation() {
        let snapshot = TopologySnapshot::new();
        let (program, args) = COMMANDS[0];
        // Missing output is a captured observation too. A later section must
        // not invoke the command again to fill in a different network state.
        snapshot.outputs[0].set(None).unwrap();
        snapshot
            .clone()
            .scope(async {
                let mut cmd = crate::platform::system_command(program);
                cmd.args(args);
                assert!(observe(cmd, Duration::from_secs(1)).await.is_none());
            })
            .await;
        assert_eq!(
            snapshot
                .outputs
                .iter()
                .filter(|cell| cell.initialized())
                .count(),
            1
        );
    }
}
