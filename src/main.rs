use clap::Parser;
use nd_300::cli::{FixArgs, Nd300Cli, Nd300Command};
use nd_300::config::{Config, OutputFormat};
use nd_300::diagnostics::{self, DiagnosticResults, DiagnosticStatus};
use nd_300::render;
use std::io::IsTerminal;

#[tokio::main]
async fn main() {
    let mut cli = Nd300Cli::parse();

    #[cfg(windows)]
    enable_utf8_console();

    let interactive = std::io::stdin().is_terminal() && std::io::stdout().is_terminal();
    let report = cli.command.is_none()
        && !(cli.dns || cli.fix || cli.clear_dns || cli.update || cli.uninstall);
    let interactive_report = interactive && report && !cli.json;
    let prefs = if interactive_report && std::env::args_os().len() == 1 {
        match nd_300::settings::start() {
            Ok(Some((mode, prefs))) => {
                cli.tech = mode == nd_300::settings::ReportMode::Technician;
                prefs
            }
            Ok(None) => return,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                std::process::exit(130)
            }
            Err(error) => {
                eprintln!("ND-300 menu: {error}");
                std::process::exit(1);
            }
        }
    } else if interactive_report {
        nd_300::settings::report_preferences()
    } else {
        Default::default()
    };
    let mut config = Config::new()
        .with_colors(!cli.no_color && !prefs.no_color && std::io::stdout().is_terminal());

    if cli.ascii || prefs.ascii {
        config = config.with_ascii();
    }
    if cli.json {
        config = config.with_json();
    }
    if cli.tech {
        config = config.with_tech_mode();
    }
    if cli.fast
        || (prefs.skip_speed
            && !(cli.speed || cli.deep || cli.max_bytes.is_some() || cli.accept_mlab))
    {
        config = config.with_skip_speed();
    }
    if cli.verbose {
        config = config.with_verbose();
    }
    if cli.yes {
        config = config.with_auto_confirm_medium_risk();
    }
    if let Some(title) = cli.title.clone() {
        config = config.with_title(title);
    }
    config = config.with_speed_duration(cli.speed_duration);
    config.speed_deep = cli.deep;
    config.speed_max_bytes = cli.max_bytes;
    config.speed_mlab_consent = cli.accept_mlab;

    // Subcommand form takes precedence over the legacy action flags.
    // Both forms produce identical behavior — the subcommand is the preferred
    // surface going forward; flags remain so older scripts keep working.
    //
    // `dns` is special: like the legacy `-d`/`--dns` flag it is *semi*-exit-early
    // (exit on failure, fall through to diagnostics on success), so it must NOT
    // go through the terminal subcommand block below. It instead sets the same
    // `run_dns` intent the flag does, making `nd300 dns` ≡ `nd300 --dns`.
    let mut run_dns = cli.dns;
    if let Some(cmd) = cli.command.clone() {
        match cmd {
            Nd300Command::Dns => run_dns = true,
            terminal => {
                let exit_code = match terminal {
                    Nd300Command::Explain { topic } => {
                        nd_300::reading_help::print_guide(topic.as_deref(), cli.json)
                    }
                    Nd300Command::Config => {
                        if !interactive || cli.json {
                            eprintln!("ND-300 settings require an interactive terminal.");
                            2
                        } else {
                            match nd_300::settings::run() {
                                Ok(()) => 0,
                                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {
                                    130
                                }
                                Err(error) => {
                                    eprintln!("Settings: {error}");
                                    1
                                }
                            }
                        }
                    }
                    Nd300Command::Fix(args) => nd_300::actions::fix::run(&config, args).await,
                    Nd300Command::Update => nd_300::actions::update::run(&config).await,
                    Nd300Command::ClearDns => nd_300::actions::clear_dns::run(&config).await,
                    Nd300Command::Uninstall => nd_300::actions::uninstall::run(&config).await,
                    Nd300Command::MigrateCleanup(args) => {
                        nd_300::actions::migrate::run(&config, args).await
                    }
                    Nd300Command::InstallTakeover(args) => nd_300::actions::takeover::run(args),
                    Nd300Command::InstallMaintenance(args) => {
                        nd_300::actions::maintenance::run(args)
                    }
                    // `Dns` is handled above (semi-exit-early), never reaches here.
                    Nd300Command::Dns => unreachable!(),
                };
                std::process::exit(exit_code);
            }
        }
    }

    // Legacy flag form: `nd300 -f`, `nd300 --update`, etc. Identical effects.
    if cli.update {
        let exit_code = nd_300::actions::update::run(&config).await;
        std::process::exit(exit_code);
    }
    if cli.uninstall {
        let exit_code = nd_300::actions::uninstall::run(&config).await;
        std::process::exit(exit_code);
    }
    if cli.fix {
        let exit_code = nd_300::actions::fix::run(&config, FixArgs::default()).await;
        std::process::exit(exit_code);
    }
    if cli.clear_dns {
        let exit_code = nd_300::actions::clear_dns::run(&config).await;
        std::process::exit(exit_code);
    }

    // Semi-exit-early: exits on failure, falls through to diagnostics on success.
    // Driven by either the `-d`/`--dns` flag or the `nd300 dns` subcommand.
    if run_dns {
        let dns_result = nd_300::actions::dns::run(&config).await;
        if dns_result != 0 {
            std::process::exit(dns_result);
        }
    }

    let run_all_cap = diagnostics::run_all_cap(&config);
    let is_json = matches!(config.format, OutputFormat::Json);
    let use_browser = interactive_report
        && config.is_tech_mode()
        && !cli.plain
        && (cli.tui || !prefs.plain)
        && std::env::var_os("TERM").is_none_or(|t| t != "dumb");
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    let future = diagnostics::run_observed(&config, run_all_cap, use_browser.then_some(tx));
    let mut scan = Box::pin(future);
    let mut print_report = true;
    let finished = if use_browser {
        use render::workspace::BrowseOutcome;
        match render::workspace::browse(&config, rx, scan.as_mut()).await {
            Ok(BrowseOutcome::Finished { results, print }) => {
                print_report = print;
                Some(*results)
            }
            Ok(BrowseOutcome::Interrupted) => {
                drop(scan);
                std::process::exit(130);
            }
            Err(error) => {
                eprintln!("Interactive display unavailable ({error}). Printing the report.");
                None
            }
        }
    } else {
        None
    };
    let results = match finished {
        Some(results) => results,
        None => tokio::select! {
            biased;
            _ = nd_300::platform::interrupt_signal() => {
                drop(scan);
                if is_json { println!("{{\"error\":\"interrupted\",\"interrupted\":true}}"); }
                else { eprintln!("Interrupted."); }
                std::process::exit(130);
            }
            results = &mut scan => results,
        },
    };
    if !print_report {
        std::process::exit(determine_exit_code(&results));
    }

    if results.timed_out && !is_json {
        eprintln!(
            "Note: diagnostics hit the {}s wall-clock cap — results below are \
             partial; checks that didn't finish are marked as timed out.",
            run_all_cap.as_secs()
        );
    }

    let output = match config.format {
        OutputFormat::Table => {
            if config.is_tech_mode() {
                render::tech_mode::render(&results, &config)
            } else {
                render::user_mode::render(&results, &config)
            }
        }
        OutputFormat::Json => render::json::render(&results, &config),
    };

    print!("{}", output);

    let exit_code = determine_exit_code(&results);
    std::process::exit(exit_code);
}

fn determine_exit_code(results: &DiagnosticResults) -> i32 {
    let statuses = [
        &results.adapters.status,
        &results.interfaces.status,
        &results.gateway.status,
        &results.dns.status,
        &results.public_ip.status,
        &results.latency.status,
        &results.speed.status,
        &results.ports.status,
    ];

    if statuses.iter().any(|s| **s == DiagnosticStatus::Fail) {
        2
    } else if statuses.iter().any(|s| **s == DiagnosticStatus::Warn) {
        1
    } else {
        0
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

#[cfg(test)]
mod tests {
    use super::*;
    use nd_300::diagnostics::DiagnosticResult;

    #[test]
    fn explicit_modes_are_mutually_exclusive() {
        let user = Nd300Cli::try_parse_from(["nd300", "--user", "--fast"]).unwrap();
        assert!(user.user && !user.tech && user.fast);
        for flag in ["-t", "--tech", "--technician"] {
            assert!(Nd300Cli::try_parse_from(["nd300", flag]).unwrap().tech);
            assert!(Nd300Cli::try_parse_from(["nd300", "--user", flag]).is_err());
        }
    }

    fn all_ok_results() -> DiagnosticResults {
        DiagnosticResults {
            timestamp: "test".to_string(),
            adapters: DiagnosticResult::ok("Adapters", "1 active"),
            interfaces: DiagnosticResult::ok("Network", "1 up"),
            gateway: DiagnosticResult::ok("Gateway", "reachable"),
            dns: DiagnosticResult::ok("DNS", "resolving"),
            public_ip: DiagnosticResult::ok("Internet", "203.0.113.1"),
            latency: DiagnosticResult::ok("Latency", "low"),
            speed: DiagnosticResult::ok("Speed", "fast"),
            ports: DiagnosticResult::ok("Ports", "open"),
            interface_details: None,
            adapter_details: None,
            gateway_details: None,
            dns_details: None,
            public_ip_details: None,
            latency_details: None,
            speed_details: None,
            port_details: None,
            technician: None,
            timed_out: false,
        }
    }

    #[test]
    fn all_ok_exits_0() {
        assert_eq!(determine_exit_code(&all_ok_results()), 0);
    }

    #[test]
    fn warn_exits_1() {
        let mut r = all_ok_results();
        r.latency = DiagnosticResult::warn("Latency", "moderate");
        assert_eq!(determine_exit_code(&r), 1);
    }

    #[test]
    fn any_fail_exits_2() {
        let mut r = all_ok_results();
        r.latency = DiagnosticResult::warn("Latency", "moderate");
        r.gateway = DiagnosticResult::fail("Gateway", "unreachable");
        assert_eq!(determine_exit_code(&r), 2);
    }

    #[test]
    fn skip_is_ignored() {
        let mut r = all_ok_results();
        r.speed = DiagnosticResult::skip("Speed", "skipped");
        assert_eq!(determine_exit_code(&r), 0);
    }

    /// Fabricated timeout rows are Fail — the exit code must stay 2 so
    /// scripts still see a degraded run, even though triage ignores them.
    #[test]
    fn timed_out_rows_still_exit_2() {
        let mut r = all_ok_results();
        r.ports = DiagnosticResult::timed_out_fail("Ports");
        r.timed_out = true;
        assert_eq!(determine_exit_code(&r), 2);
    }
}
