use clap::Parser;
use nd_300::cli::{SpeedQXCli, SpeedQXCommand};
use nd_300::speedtest::display::{render_results, SpeedQXDisplay};
use nd_300::speedtest::{
    engine_v6::run_detailed, measurement_v6::profile, plan_v6::Job, Phase, ProviderSet,
    SpeedTestConfig,
};
use std::sync::Mutex;

/// A recheck changes the number of remaining jobs. Show the real pass and role
/// instead of guessing a total at startup.
struct DisplayState {
    display: SpeedQXDisplay,
    current_phase: Option<Phase>,
    current_bar: Option<indicatif::ProgressBar>,
    current_step: u32,
}

impl DisplayState {
    fn label_for_phase(&self, phase: Phase) -> &'static str {
        match phase {
            Phase::CfLatency => "Measuring idle HTTP latency",
            Phase::CfDownload => "Download (Cloudflare)",
            Phase::CfUpload => "Upload (Cloudflare)",
            Phase::Ndt7Discovery => "Finding nearest M-Lab server",
            Phase::Ndt7Download => "Download (M-Lab NDT7)",
            Phase::Ndt7Upload => "Upload (M-Lab NDT7)",
            Phase::MsakDiscovery => "Finding nearest M-Lab MSAK server",
            Phase::MsakDownload => "Download (M-Lab MSAK, multi-stream)",
            Phase::MsakUpload => "Upload (M-Lab MSAK, multi-stream)",
            Phase::LsDiscovery => "Finding nearest LibreSpeed server",
            Phase::LsDownload => "Download (LibreSpeed)",
            Phase::LsUpload => "Upload (LibreSpeed)",
            Phase::FcDiscovery => "Connecting to Netflix CDN",
            Phase::FcDownload => "Download (fast.com)",
            Phase::FcUpload => "Upload (fast.com)",
            Phase::CfyLatency => "Measuring latency (CacheFly)",
            Phase::CfyDownload => "Download (CacheFly)",
            Phase::VultrDiscovery => "Selecting nearest Vultr PoP",
            Phase::VultrLatency => "Measuring latency (Vultr)",
            Phase::VultrDownload => "Download (Vultr)",
            Phase::AnqDiscovery => "Connecting to Apple edge",
            Phase::AnqDownload => "Download (Apple networkQuality)",
            Phase::AnqUpload => "Upload (Apple networkQuality)",
            Phase::Computing => "Results computed",
        }
    }

    fn is_progress_phase(&self, phase: Phase) -> bool {
        matches!(
            phase,
            Phase::CfDownload
                | Phase::CfUpload
                | Phase::Ndt7Download
                | Phase::Ndt7Upload
                | Phase::MsakDownload
                | Phase::MsakUpload
                | Phase::LsDownload
                | Phase::LsUpload
                | Phase::FcDownload
                | Phase::FcUpload
                | Phase::CfyDownload
                | Phase::VultrDownload
                | Phase::AnqDownload
                | Phase::AnqUpload
        )
    }

    fn handle_phase(&mut self, phase: Phase, progress: f64, job: Option<&Job>, live: Option<f64>) {
        if self.current_phase != Some(phase) {
            if let Some(bar) = self.current_bar.take() {
                bar.finish_and_clear();
            }
            self.current_phase = Some(phase);
            if phase == Phase::Computing {
                return;
            }
            self.current_step += 1;
            let text = self.label_for_phase(phase);
            self.current_bar = Some(if self.is_progress_phase(phase) {
                self.display.create_progress_bar(self.current_step, 0, text)
            } else {
                self.display.create_spinner(self.current_step, 0, text)
            });
        }
        if let Some(bar) = &self.current_bar {
            if self.is_progress_phase(phase) {
                bar.set_position((progress.clamp(0., 1.) * 100.) as u64);
                if let Some(job) = job {
                    bar.set_message(job.progress_label(self.label_for_phase(phase), live));
                }
            }
        }
        if progress >= 1. {
            if let Some(bar) = self.current_bar.take() {
                bar.finish_and_clear();
            }
            self.current_phase = None;
        }
    }
}

#[tokio::main]
async fn main() {
    let cli = SpeedQXCli::parse();

    #[cfg(windows)]
    enable_utf8_console();

    // Subcommand form takes precedence over the legacy --update flag.
    if let Some(cmd) = cli.command.clone() {
        match cmd {
            SpeedQXCommand::Update => {
                let mut config = nd_300::config::Config::new().with_colors(!cli.no_color);
                if cli.json {
                    config = config.with_json();
                }
                let exit_code = nd_300::actions::update::run(&config).await;
                std::process::exit(exit_code);
            }
        }
    }

    // Legacy flag form: `speedqx --update`.
    if cli.update {
        let mut config = nd_300::config::Config::new().with_colors(!cli.no_color);
        if cli.json {
            config = config.with_json();
        }
        let exit_code = nd_300::actions::update::run(&config).await;
        std::process::exit(exit_code);
    }

    let use_ascii = cli.ascii;
    let use_colors = !cli.no_color;
    let json_mode = cli.json;
    let fast = !cli.deep;

    let provider_set = if fast {
        ProviderSet::Fast
    } else {
        ProviderSet::All
    };

    let config = SpeedTestConfig {
        duration: cli.duration,
        fastcom_duration: cli.fastcom_duration,
        latency_probes: cli.latency_probes,
        provider_set,
        msak_enabled: !cli.skip_msak,
        apple_enabled: !cli.skip_apple,
        use_colors,
        max_bytes: cli.max_bytes,
        mlab_consent: cli.accept_mlab,
        ..SpeedTestConfig::default()
    };

    let policy = profile(cli.deep);
    if !json_mode {
        SpeedQXDisplay::new(use_ascii, use_colors, json_mode).print_header();
        println!(
            "  {} · up to {} seconds · up to {} payload bytes",
            if fast { "Quick" } else { "Deep" },
            policy.cap_ms / 1000,
            config.max_bytes.unwrap_or(policy.default_max_bytes)
        );
        if cli.accept_mlab {
            println!("  M-Lab publishes measurement results and your IP address.");
        } else {
            println!("  M-Lab is off. Cloudflare and Clouvider are eligible without sharing results with M-Lab.");
        }
        println!();
    }
    let state = Mutex::new(DisplayState {
        display: SpeedQXDisplay::new(use_ascii, use_colors, json_mode),
        current_phase: None,
        current_bar: None,
        current_step: 0,
    });
    let cancellation = config.cancel.clone();
    let running = run_detailed(
        config,
        move |phase, pct, job, live| {
            if !json_mode {
                if let Ok(mut state) = state.lock() {
                    state.handle_phase(phase, pct, job, live);
                }
            }
        },
        None,
    );
    tokio::pin!(running);
    let result = tokio::select! {
        result = &mut running => result,
        _ = tokio::signal::ctrl_c() => {
            cancellation.store(true, std::sync::atomic::Ordering::Relaxed);
            running.await
        }
    };
    if json_mode {
        match serde_json::to_string_pretty(&result) {
            Ok(json) => println!("{}", json),
            Err(e) => {
                eprintln!("Error serializing results: {}", e);
                std::process::exit(1);
            }
        }
    } else {
        println!();
        print!("{}", render_results(&result, use_ascii, use_colors));
    }

    if cancellation.load(std::sync::atomic::Ordering::Relaxed) {
        std::process::exit(130);
    }
    // An established stall is a measured zero. Missing evidence is different.
    let measured = result
        .measurement
        .as_ref()
        .is_some_and(|m| m.download.sustained_mbps.is_some() || m.upload.sustained_mbps.is_some());
    if !measured {
        std::process::exit(2);
    }
}

#[cfg(windows)]
fn enable_utf8_console() {
    use std::io::IsTerminal;
    if std::io::stdout().is_terminal() {
        unsafe {
            winapi::um::wincon::SetConsoleOutputCP(65001);
        }
    }
}
