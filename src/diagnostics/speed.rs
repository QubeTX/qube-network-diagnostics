use indicatif::{ProgressBar, ProgressStyle};

use crate::config::Config;
use crate::speedtest::{self, Phase, SpeedTestConfig, SpeedTestResult, TestDuration};

use super::DiagnosticResult;

pub async fn check(config: &Config) -> (DiagnosticResult, Option<SpeedTestResult>) {
    check_with_progress(
        config,
        !matches!(config.format, crate::config::OutputFormat::Json),
    )
    .await
}

pub(super) async fn check_with_progress(
    config: &Config,
    visible: bool,
) -> (DiagnosticResult, Option<SpeedTestResult>) {
    let st_config = SpeedTestConfig {
        duration: TestDuration::Seconds(config.speed_duration),
        fastcom_duration: TestDuration::Auto,
        latency_probes: 10,
        provider_set: if config.speed_deep {
            speedtest::ProviderSet::All
        } else {
            speedtest::ProviderSet::Fast
        },
        // The shared profile owns discovery, pass selection and verification.
        msak_enabled: true,
        apple_enabled: false,
        use_colors: config.use_colors,
        max_bytes: config.speed_max_bytes,
        mlab_consent: config.speed_mlab_consent,
        ..SpeedTestConfig::default()
    };

    // Single progress bar covering all phases
    let pb = if visible {
        create_progress_bar(config)
    } else {
        ProgressBar::hidden()
    };
    let pb_clone = pb.clone();

    let result = speedtest::engine_v6::run_detailed(
        st_config,
        move |phase, progress, job, live| {
            update_progress(&pb_clone, phase, progress, job, live);
        },
        None,
    )
    .await;

    pb.finish_and_clear();

    (as_diagnostic(&result), Some(result))
}

fn as_diagnostic(result: &SpeedTestResult) -> DiagnosticResult {
    let summary = format_speed_summary(result);
    match determine_speed_status(result) {
        SpeedStatus::Good => DiagnosticResult::ok("Speed", summary),
        SpeedStatus::Warning(note) => {
            DiagnosticResult::warn("Speed", format!("{}\n{}", summary, note))
        }
        SpeedStatus::Poor(note) => {
            DiagnosticResult::warn("Speed", format!("{}\n{}", summary, note))
        }
        // No provider returned a usable measurement — report an honest failure
        // (exit 2) rather than a misleading "too slow" warning built on a
        // 0.00 Mbps aggregate. The standalone summary intentionally omits the
        // "0.00 Mbps down / up" line since nothing was actually measured.
        SpeedStatus::Failed => {
            let message = match result.measurement.as_ref().map(|m| m.stop_reason.as_str()) {
                Some("byte-limit") => {
                    "The data limit was reached before either direction could be measured"
                }
                Some("time-limit") => {
                    "The time limit was reached before either direction could be measured"
                }
                Some("cancelled") => {
                    "Speed test cancelled before either direction could be measured"
                }
                Some("network-change") => {
                    "The network changed before either direction could be measured"
                }
                _ => "Speed test failed — no provider returned a usable speed",
            };
            DiagnosticResult::fail("Speed", message)
        }
    }
}

fn create_progress_bar(config: &Config) -> ProgressBar {
    let pb = ProgressBar::new(100);
    let template = if config.use_colors {
        "  {spinner:.cyan} {msg}  [{bar:30.cyan/dim}] {pos}% of phase"
    } else {
        "  {spinner} {msg}  [{bar:30}] {pos}% of phase"
    };
    pb.set_style(
        ProgressStyle::default_bar()
            .template(template)
            .unwrap_or_else(|_| ProgressStyle::default_bar())
            .progress_chars("━╸─"),
    );
    pb.set_message("Starting...");
    pb
}

fn update_progress(
    pb: &ProgressBar,
    phase: Phase,
    progress: f64,
    job: Option<&speedtest::plan_v6::Job>,
    live: Option<f64>,
) {
    // This percentage belongs to the current phase. A repeated Deep source
    // must not pretend the whole run is 99% complete or move a global ETA backward.
    let msg = match phase {
        Phase::CfLatency => "Idle HTTP latency",
        Phase::CfDownload => "Cloudflare download",
        Phase::CfUpload => "Cloudflare upload",
        Phase::Ndt7Discovery => "NDT7 discovery (single stream)",
        Phase::Ndt7Download => "NDT7 download (single stream)",
        Phase::Ndt7Upload => "NDT7 upload (single stream)",
        Phase::MsakDiscovery => "MSAK discovery",
        Phase::MsakDownload => "MSAK download",
        Phase::MsakUpload => "MSAK upload",
        Phase::LsDiscovery => "LibreSpeed discovery",
        Phase::LsDownload => "LibreSpeed download",
        Phase::LsUpload => "LibreSpeed upload",
        Phase::FcDiscovery => "fast.com discovery",
        Phase::FcDownload => "fast.com download",
        Phase::FcUpload => "fast.com upload",
        Phase::CfyLatency => "CacheFly connection",
        Phase::CfyDownload => "CacheFly download",
        Phase::VultrDiscovery | Phase::VultrLatency => "Vultr connection",
        Phase::VultrDownload => "Vultr download",
        Phase::AnqDiscovery | Phase::AnqDownload | Phase::AnqUpload => "Apple networkQuality",
        Phase::Computing => "Computing result",
    };
    pb.set_position((progress.clamp(0.0, 1.0) * 100.0) as u64);
    if let Some(job) = job {
        pb.set_message(job.progress_label(msg, live));
    } else {
        pb.set_message(msg);
    }
}

fn format_speed_summary(result: &SpeedTestResult) -> String {
    if let Some(m) = &result.measurement {
        let format = |v: Option<f64>| {
            v.map(|rate| format!("{rate:.2} Mbps"))
                .unwrap_or_else(|| "unavailable".into())
        };
        let mut summary = format!(
            "{} down / {} up (sustained, {})",
            format(m.download.sustained_mbps),
            format(m.upload.sustained_mbps),
            m.stop_reason
        );
        for (name, loaded) in [
            ("Download", &m.latency.download),
            ("Upload", &m.latency.upload),
        ] {
            if let Some(delta) = loaded.delta {
                summary.push_str(&format!("\n{name} HTTP delay: {delta:+.1} ms vs idle"));
            }
        }
        return summary;
    }
    let dl = speedtest::format_mbps(result.download_mbps);
    let ul = speedtest::format_mbps(result.upload_mbps);

    match result.ping_ms {
        Some(ping) => format!("{} down / {} up ({}ms)", dl, ul, ping.round() as u64),
        None => format!("{} down / {} up", dl, ul),
    }
}

enum SpeedStatus {
    Good,
    Warning(String),
    Poor(String),
    /// Every provider errored (or returned zero throughput) — nothing was
    /// actually measured. Distinct from a genuinely slow-but-working link.
    Failed,
}

fn determine_speed_status(result: &SpeedTestResult) -> SpeedStatus {
    if let Some(m) = &result.measurement {
        if m.download.sustained_mbps.is_none() && m.upload.sustained_mbps.is_none() {
            return SpeedStatus::Failed;
        }
        if m.download.sustained_mbps.is_none() || m.upload.sustained_mbps.is_none() {
            return SpeedStatus::Warning(
                "Partial measurement: one direction is unavailable".into(),
            );
        }
        let unresolved: Vec<_> = [("download", &m.download), ("upload", &m.upload)]
            .into_iter()
            .filter_map(|(name, dir)| (dir.qualification == "provisional").then_some(name))
            .collect();
        if !unresolved.is_empty() {
            return SpeedStatus::Warning(format!(
                "Provisional {}. At least one network lacked a matching recheck.",
                unresolved.join(" and ")
            ));
        }
        if m.stop_reason != "complete" {
            return SpeedStatus::Warning(format!("Run ended: {}", m.stop_reason));
        }
    }
    // A run counts as "measured" only if at least one provider succeeded
    // (no error) AND reported positive throughput in either direction. The
    // `> 0.0` guard is critical: a real-but-slow link (e.g. 0.3 Mbps) has a
    // successful provider with positive throughput, so it stays Poor → Warn.
    // Only an all-errored / all-zero run is Failed → Fail (exit 2).
    let measured = result.measurement.as_ref().map_or_else(
        || {
            result.providers.iter().any(|p| {
                p.error.is_none()
                    && (p.download_mbps.unwrap_or(0.0) > 0.0 || p.upload_mbps.unwrap_or(0.0) > 0.0)
            })
        },
        |m| m.download.sustained_mbps.is_some() || m.upload.sustained_mbps.is_some(),
    );
    if !measured {
        return SpeedStatus::Failed;
    }

    let download = result.download_mbps;
    let upload = result.upload_mbps;

    if download < 5.0 {
        SpeedStatus::Poor("Download too slow for most activities".to_string())
    } else if upload < 1.0 {
        SpeedStatus::Poor("Upload too slow for video calls".to_string())
    } else if download < 25.0 {
        SpeedStatus::Warning("May struggle with HD streaming".to_string())
    } else if upload < 5.0 {
        SpeedStatus::Warning("Upload may be slow for video calls".to_string())
    } else {
        SpeedStatus::Good
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diagnostics::DiagnosticStatus;
    use crate::speedtest::{
        statistics, AgreementInfo, MergedDirection, ProviderAvailability, ProviderResult,
    };

    /// Build a ProviderResult with the given outcome. `error` Some marks a
    /// failed provider; `dl`/`ul` are Option throughput values.
    fn provider(error: Option<&str>, dl: Option<f64>, ul: Option<f64>) -> ProviderResult {
        let availability = if error.is_some() {
            ProviderAvailability::Failed
        } else {
            ProviderAvailability::Ran
        };
        ProviderResult {
            provider: "Test".to_string(),
            server: "test-server".to_string(),
            location: None,
            ping_ms: None,
            jitter_ms: None,
            download_mbps: dl,
            upload_mbps: ul,
            download_bytes: 0,
            upload_bytes: 0,
            download_duration_s: 0.0,
            upload_duration_s: 0.0,
            packet_loss_pct: None,
            error: error.map(|e| e.to_string()),
            bandwidth_samples: None,
            availability,
            latency_stats: None,
            loaded_latency: None,
        }
    }

    fn direction(download: f64, upload: f64) -> MergedDirection {
        MergedDirection {
            download,
            upload,
            download_ci: None,
            upload_ci: None,
        }
    }

    fn result(
        providers: Vec<ProviderResult>,
        download_mbps: f64,
        upload_mbps: f64,
    ) -> SpeedTestResult {
        SpeedTestResult {
            measurement: None,
            http_latency: None,
            warnings: vec![],
            methodology_version: "4.0",
            platform: "cli",
            provider_set: "diagnostic",
            ping_ms: None,
            jitter_ms: None,
            jitter_rfc3550: None,
            download_mbps,
            upload_mbps,
            packet_loss_pct: None,
            capacity: direction(download_mbps, upload_mbps),
            consensus: direction(download_mbps, upload_mbps),
            agreement: AgreementInfo {
                i2: None,
                band: statistics::AgreementBand::Insufficient,
            },
            upload_agreement: None,
            rpm: None,
            bufferbloat: None,
            latency_stats: None,
            providers,
            duration_s: 0.0,
            stability: None,
            provider_divergence: None,
            confidence_intervals: None,
            merge_exclusions: Vec::new(),
        }
    }

    #[test]
    fn all_errored_providers_report_failed() {
        // Every provider errored; throughput None and aggregate 0.0/0.0.
        let res = result(
            vec![
                provider(Some("connect failed"), None, None),
                provider(Some("discovery failed"), None, None),
            ],
            0.0,
            0.0,
        );
        assert!(matches!(determine_speed_status(&res), SpeedStatus::Failed));
    }

    #[test]
    fn all_zero_throughput_reports_failed() {
        // Providers "succeeded" (no error) but reported zero throughput —
        // still nothing measured, so Failed.
        let res = result(vec![provider(None, Some(0.0), Some(0.0))], 0.0, 0.0);
        assert!(matches!(determine_speed_status(&res), SpeedStatus::Failed));
    }

    #[test]
    fn slow_but_working_link_is_poor_not_failed() {
        // A real link that's genuinely slow: a successful provider with a
        // small positive download. Must be Poor (→ Warn), NOT Failed. This
        // guards against the false-Fail on a working-but-slow connection.
        let res = result(vec![provider(None, Some(0.3), None)], 0.3, 0.0);
        match determine_speed_status(&res) {
            SpeedStatus::Poor(_) => {}
            other => panic!(
                "expected Poor for a slow-but-working link, got {:?}",
                std::mem::discriminant(&other)
            ),
        }
    }

    #[test]
    fn check_maps_failed_to_fail_status() {
        // Verify the enum → DiagnosticResult mapping: an all-errored run
        // becomes a Fail-status diagnostic (which aggregates to exit 2),
        // with an honest standalone summary (no "0.00 Mbps" line).
        let res = result(vec![provider(Some("connect failed"), None, None)], 0.0, 0.0);
        let status = determine_speed_status(&res);
        assert!(matches!(status, SpeedStatus::Failed));

        let diag = as_diagnostic(&res);
        assert_eq!(diag.status, DiagnosticStatus::Fail);
        assert!(!diag.summary.contains("0.00"));
    }

    #[tokio::test]
    async fn insufficient_budget_is_explained_in_the_diagnostic() {
        let mut config = Config::new();
        config.speed_max_bytes = Some(1);
        let (diag, result) = check_with_progress(&config, false).await;
        assert_eq!(diag.status, DiagnosticStatus::Fail);
        assert!(diag.summary.contains("data limit"));
        assert_eq!(
            result.unwrap().methodology_version,
            speedtest::METHODOLOGY_VERSION
        );
    }

    #[test]
    fn good_link_with_one_failed_provider_is_not_failed() {
        // Mixed: one provider failed, one succeeded with good throughput.
        // The successful provider means the run was measured → not Failed.
        let res = result(
            vec![
                provider(Some("connect failed"), None, None),
                provider(None, Some(120.0), Some(40.0)),
            ],
            120.0,
            40.0,
        );
        assert!(matches!(determine_speed_status(&res), SpeedStatus::Good));
    }
}
