use std::{future::Future, panic::AssertUnwindSafe, time::Duration};

use futures_util::FutureExt;
use serde::Serialize;
use tokio::sync::{mpsc::UnboundedSender, watch};

use super::{
    live::{Progress, SectionEvent},
    topology::{self, TopologySnapshot},
    *,
};

pub async fn run_all(config: &Config, cap: Duration) -> DiagnosticResults {
    run_observed(config, cap, None).await
}

pub async fn run_observed(
    config: &Config,
    cap: Duration,
    sender: Option<UnboundedSender<SectionEvent>>,
) -> DiagnosticResults {
    let snapshot = TopologySnapshot::new();
    let mut results = DiagnosticResults::pending(config, &snapshot.timestamp);
    let progress = Progress::new(sender);
    let path = snapshot.path_changed.subscribe();
    let collect = snapshot.clone().scope(async {
        let mut scan = Box::pin(collect_sections(
            config,
            &snapshot,
            &path,
            &progress,
            &mut results,
        ));
        // Returning from the path watcher signals the active probes, but does
        // not abandon unrelated checks or overwrite earlier valid findings.
        tokio::select! {
            () = &mut scan => (),
            () = topology::watch_path(&snapshot) => scan.await,
        }
    });
    results.timed_out = tokio::time::timeout(cap, Box::pin(collect)).await.is_err();
    if let Some(tech) = &mut results.technician {
        tech.unfinished_checks = progress.unfinished();
        tech.interrupted_checks = progress.interruptions();
    }
    results
}

impl DiagnosticResults {
    fn pending(config: &Config, timestamp: &str) -> Self {
        // Unfinished core checks already have their deadline verdict; completed
        // futures replace exactly one row and its payload before notifying UI.
        let pending = DiagnosticResult::timed_out_fail;
        Self {
            timestamp: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            adapters: pending("Adapters"),
            interfaces: pending("Network"),
            gateway: pending("Gateway"),
            dns: pending("DNS"),
            public_ip: pending("Internet"),
            latency: pending("Latency"),
            ports: pending("Ports"),
            speed: DiagnosticResult::skip(
                "Speed",
                if config.skip_speed {
                    "Speed test skipped (--fast)"
                } else {
                    "Skipped — diagnostics timed out"
                },
            ),
            adapter_details: Some(Vec::new()),
            interface_details: Some(Vec::new()),
            gateway_details: None,
            dns_details: None,
            public_ip_details: None,
            latency_details: Some(Vec::new()),
            port_details: Some(Vec::new()),
            speed_details: None,
            technician: config.is_tech_mode().then(|| TechnicianResults {
                topology_timestamp: timestamp.to_owned(),
                ..Default::default()
            }),
            timed_out: false,
        }
    }
}

async fn core<T: Serialize, D: Into<Option<T>>>(
    key: &'static str,
    status: &mut DiagnosticResult,
    data: &mut Option<T>,
    progress: &Progress,
    path: Option<&watch::Receiver<bool>>,
    check: impl Future<Output = (DiagnosticResult, D)>,
) {
    let result = AssertUnwindSafe(async {
        match path {
            Some(path) => {
                let reading = topology::while_stable(path, check).await?;
                topology::finish_on_same_path(reading).await
            }
            None => Some(check.await),
        }
    })
    .catch_unwind()
    .await;
    match result {
        Ok(Some((verdict, details))) => {
            *status = verdict;
            *data = details.into();
        }
        Ok(None) => {
            *status = DiagnosticResult::skip(
                status.category.clone(),
                "Interrupted — network path changed",
            );
            *data = None;
        }
        Err(_) => {
            *status = DiagnosticResult::skip(
                status.category.clone(),
                "Check unavailable — collector stopped unexpectedly",
            );
            *data = None;
        }
    }
    progress.publish(key, Some(status), data);
}

async fn collect_sections(
    config: &Config,
    snapshot: &TopologySnapshot,
    path: &watch::Receiver<bool>,
    progress: &Progress,
    r: &mut DiagnosticResults,
) {
    tokio::join!(
        Box::pin(core(
            "adapters",
            &mut r.adapters,
            &mut r.adapter_details,
            progress,
            None,
            adapters::check()
        )),
        Box::pin(core(
            "interfaces",
            &mut r.interfaces,
            &mut r.interface_details,
            progress,
            None,
            async { interfaces::check_with_snapshot(snapshot.native().await).await }
        )),
        Box::pin(core(
            "gateway",
            &mut r.gateway,
            &mut r.gateway_details,
            progress,
            Some(path),
            async {
                let native = snapshot.native().await;
                let gateway = native.gateway();
                if gateway.is_none()
                    && (native.interfaces.is_empty() || native.default_interface.is_some())
                {
                    (
                        DiagnosticResult::skip(
                            "Gateway",
                            "No measurable gateway address in the interface inventory",
                        ),
                        None,
                    )
                } else {
                    let (result, mut detail) = gateway::check_at(gateway).await;
                    if let Some(info) = &mut detail {
                        info.interface = native.default_interface.as_ref().map(|i| i.name.clone());
                    }
                    (result, detail)
                }
            }
        )),
        Box::pin(core(
            "dns",
            &mut r.dns,
            &mut r.dns_details,
            progress,
            Some(path),
            dns::check()
        )),
        Box::pin(core(
            "public_ip",
            &mut r.public_ip,
            &mut r.public_ip_details,
            progress,
            Some(path),
            public_ip::check()
        )),
        Box::pin(core(
            "latency",
            &mut r.latency,
            &mut r.latency_details,
            progress,
            Some(path),
            latency::check()
        )),
        Box::pin(core(
            "ports",
            &mut r.ports,
            &mut r.port_details,
            progress,
            Some(path),
            ports::check()
        )),
        async {
            if config.is_tech_mode() {
                snapshot.prime().await;
            }
        },
    );
    if config.skip_speed {
        progress.publish("speed", Some(&r.speed), &r.speed_details);
    } else {
        r.speed = DiagnosticResult::timed_out_fail("Speed");
        let visible = progress.sender.is_none()
            && !matches!(config.format, crate::config::OutputFormat::Json);
        Box::pin(core(
            "speed",
            &mut r.speed,
            &mut r.speed_details,
            progress,
            Some(path),
            Box::pin(speed::check_with_progress(config, visible)),
        ))
        .await;
    }
    if let Some(tech) = &mut r.technician {
        // Slow WMI driver metadata must not hold up the actual measurements.
        // Both branches remain owned by the scan and share its deadline.
        tokio::join!(
            async {
                if let Some(adapters) = &mut r.adapter_details {
                    adapters::enrich_driver_info(adapters).await;
                    progress.publish("adapters", Some(&r.adapters), adapters);
                }
            },
            async {
                let cache = shared_cache::SharedCache::from_snapshot(snapshot.native().await).await;
                Box::pin(collect_deep(
                    config,
                    &cache,
                    r.public_ip_details.as_ref(),
                    path,
                    progress,
                    tech,
                ))
                .await;
            }
        );
    }
}

async fn deep<T: Serialize>(
    key: &'static str,
    output: &mut Option<T>,
    progress: &Progress,
    path: Option<&watch::Receiver<bool>>,
    check: impl Future<Output = Option<T>>,
) {
    let guarded = async {
        match path {
            Some(path) => match topology::while_stable(path, check).await {
                Some(result) => match topology::finish_on_same_path(result).await {
                    Some(value) => value,
                    None => {
                        progress.interrupt(key);
                        None
                    }
                },
                None => {
                    progress.interrupt(key);
                    None
                }
            },
            None => check.await,
        }
    };
    *output = AssertUnwindSafe(guarded)
        .catch_unwind()
        .await
        .unwrap_or_default();
    progress.finish_deep(key, output);
}

async fn collect_deep(
    config: &Config,
    cache: &shared_cache::SharedCache,
    public_ip: Option<&public_ip::PublicIpInfo>,
    path: &watch::Receiver<bool>,
    progress: &Progress,
    tech: &mut TechnicianResults,
) {
    // Keep the Windows stack bounded and store each completion before waiting
    // for its peers. Dropping this scope drops all pending probe futures.
    macro_rules! section {
        ($field:ident, $path:expr, $check:expr) => {
            Box::pin(deep(
                stringify!($field),
                &mut tech.$field,
                progress,
                $path,
                $check,
            ))
        };
    }
    tokio::join!(
        section!(arp_table, None, arp::collect()),
        section!(routing_table, None, routing_table::collect()),
        section!(
            active_connections,
            None,
            connections::collect_with_cache(cache)
        ),
        section!(
            listening_ports,
            None,
            listening_ports::collect_with_cache(cache)
        ),
        section!(dhcp_info, Some(path), dhcp::collect_with_cache(cache)),
        section!(protocol_stats, None, protocol_stats::collect()),
        section!(
            adapter_hw_stats,
            None,
            adapter_hw_stats::collect_with_cache(cache)
        ),
        section!(proxy_config, None, proxy::collect()),
        section!(vpn_info, Some(path), vpn::collect_with_cache(cache)),
        section!(firewall_info, None, firewall::collect()),
        section!(dns_cache, None, dns_cache::collect()),
        section!(ipv6_info, Some(path), ipv6::collect_with_cache(cache)),
        section!(mtu_info, None, mtu::collect()),
        section!(
            connection_states,
            None,
            connection_states::collect_with_cache(cache)
        ),
        section!(
            reverse_dns,
            Some(path),
            reverse_dns::collect_with_cache(cache)
        ),
        section!(tls_inspection, Some(path), tls_inspection::collect()),
        section!(
            traffic_counters,
            None,
            traffic_counters::collect_with_cache(cache)
        ),
        section!(wifi, Some(path), wifi::collect()),
        section!(dns_benchmark, Some(path), dns_benchmark::collect()),
        section!(captive_portal, Some(path), captive_portal::collect()),
        section!(clock_sync, Some(path), ntp::collect()),
        // These long probes need no results from the checks above. Keep
        // them between the speed test and the separate bufferbloat load.
        section!(route_path, Some(path), route_path::collect()),
        section!(packet_loss, Some(path), packet_loss::collect()),
        section!(path_mtu, Some(path), mtu::probe_path_mtu()),
    );
    section!(nat_analysis, Some(path), async {
        nat::analyze(
            cache.gateway_ip.as_deref(),
            public_ip,
            tech.route_path.as_ref().map(|r| r.hops.as_slice()),
        )
    })
    .await;
    section!(arp_health, None, async {
        arp::assess_health(tech.arp_table.as_deref(), cache.gateway_ip.as_deref())
    })
    .await;
    section!(bufferbloat, Some(path), bufferbloat::collect(config)).await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn deadline_retains_a_reading_while_a_sibling_is_pending() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let progress = Progress::new(Some(tx));
        let mut dns = None;
        let mut loss = None::<u32>;
        let scan = async {
            tokio::join!(
                deep("dns_benchmark", &mut dns, &progress, None, async {
                    Some(17_u32)
                }),
                deep(
                    "packet_loss",
                    &mut loss,
                    &progress,
                    None,
                    std::future::pending()
                ),
            );
        };
        tokio::pin!(scan);
        tokio::select! {
            () = &mut scan => panic!("slow probe returned early"),
            event = rx.recv() => {
                let event = event.unwrap();
                assert_eq!(event.key, "dns_benchmark");
                assert_eq!(event.value, 17);
            }
        }
        assert!(tokio::time::timeout(Duration::from_millis(1), scan)
            .await
            .is_err());
        assert!(!progress.unfinished().contains(&"dns_benchmark"));
        assert!(progress.unfinished().contains(&"packet_loss"));
    }
}
