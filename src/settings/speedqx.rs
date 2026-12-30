//! The interactive SpeedQX launcher owns its consent setting. A direct test,
//! an ND-300 scan or a change to ND-300's preferences never uses this file.
use super::{
    interactive,
    launcher::{Launcher, Page},
};
use crate::speedtest::measurement_v6::profile;
use serde::{Deserialize, Serialize};
use std::io;

#[derive(Default, Serialize, Deserialize)]
struct Permission {
    mlab_consent: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    Test { deep: bool, mlab_consent: bool },
    Saved(bool),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Action {
    Quick,
    Deep,
    Configure,
    Save(bool),
    Back,
}

fn limits(deep: bool) -> String {
    let policy = profile(deep);
    let seconds = policy.cap_ms / 1000;
    let time = if seconds.is_multiple_of(60) {
        format!("{} min", seconds / 60)
    } else {
        format!("{seconds} sec")
    };
    format!(
        "up to {time} / {} GB",
        policy.default_max_bytes / 1_000_000_000
    )
}

impl Page<Action> {
    fn start(allowed: bool) -> Self {
        Self {
            brand: "SpeedQX",
            title: "Internet speed test",
            rows: vec![
                ("Quick", limits(false), Action::Quick),
                ("Deep", limits(true), Action::Deep),
                (
                    "Configure",
                    format!("M-Lab {}", if allowed { "on" } else { "off" }),
                    Action::Configure,
                ),
            ],
            info: if allowed {
                "M-Lab publishes your IP address and results. Configure to opt out."
            } else {
                "Quick compares two networks. Deep repeats with more routes."
            },
            back: None,
        }
    }

    fn configure(allowed: bool, standalone: bool) -> Self {
        let current = |on| {
            if on == allowed {
                "Current".into()
            } else {
                String::new()
            }
        };
        Self {
            brand: "SpeedQX",
            title: "Configure / M-Lab",
            rows: vec![
                ("Off", current(false), Action::Save(false)),
                ("Allow and save", current(true), Action::Save(true)),
            ],
            info: "M-Lab publishes your IP address and test results. Your choice applies only to tests started from this menu.",
            back: (!standalone).then_some(Action::Back),
        }
    }
}

pub fn run(config_only: bool, color: bool) -> io::Result<Outcome> {
    if !interactive() {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "speedqx config requires an interactive terminal",
        ));
    }
    let path = super::path()
        .ok()
        .map(|path| path.with_file_name("speedqx.json"));
    let mut launcher = Launcher::new(color);
    choose(config_only, path.as_deref(), |page, selected| {
        launcher.pick(page, selected)
    })
}

fn choose(
    config_only: bool,
    path: Option<&std::path::Path>,
    mut pick: impl FnMut(Page<Action>, usize) -> io::Result<Option<Action>>,
) -> io::Result<Outcome> {
    let mut permission: Permission = path
        .and_then(|file| super::read_settings(file).ok())
        .unwrap_or_default();
    let mut configure = config_only;
    let mut selected = 0;
    loop {
        let allowed = permission.mlab_consent;
        let action = if configure {
            pick(Page::configure(allowed, config_only), usize::from(allowed))?
        } else {
            pick(Page::start(allowed), selected)?
        };
        let Some(action) = action else {
            return Ok(Outcome::Quit);
        };
        match action {
            Action::Quick | Action::Deep => {
                return Ok(Outcome::Test {
                    deep: action == Action::Deep,
                    mlab_consent: allowed,
                })
            }
            Action::Configure => {
                // A stray Enter after returning must not launch a transfer.
                selected = 2;
                configure = true;
            }
            Action::Back => configure = false,
            Action::Save(value) => {
                let file =
                    path.ok_or_else(|| io::Error::other("Cannot locate your settings folder"))?;
                permission.mlab_consent = value;
                super::write(file, &permission).map_err(|err| {
                    io::Error::new(
                        err.kind(),
                        format!("Could not save M-Lab permission: {err}"),
                    )
                })?;
                if config_only {
                    return Ok(Outcome::Saved(value));
                }
                configure = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    fn menu(path: &Path, config_only: bool, keys: &str) -> io::Result<Outcome> {
        let mut input = keys.as_bytes();
        choose(config_only, Some(path), |page, _| {
            page.plain(&mut input, io::sink())
        })
    }

    #[test]
    fn consent_is_explicit_saved_and_revocable_before_either_profile() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("speedqx.json");
        let quick = |mlab_consent| Outcome::Test {
            deep: false,
            mlab_consent,
        };
        let deep = |mlab_consent| Outcome::Test {
            deep: true,
            mlab_consent,
        };
        assert_eq!(menu(&file, false, "1\n").unwrap(), quick(false));
        assert_eq!(menu(&file, false, "3\n0\n2\n").unwrap(), deep(false));
        assert!(!file.exists());
        assert_eq!(menu(&file, false, "3\n2\n2\n").unwrap(), deep(true));
        assert_eq!(menu(&file, false, "1\n").unwrap(), quick(true));
        assert_eq!(menu(&file, true, "1\n").unwrap(), Outcome::Saved(false));
        assert_eq!(menu(&file, false, "2\n").unwrap(), deep(false));
        assert_eq!(menu(&file, true, "2\n").unwrap(), Outcome::Saved(true));
        assert_eq!(menu(&file, false, "3\n1\n1\n").unwrap(), quick(false));
    }

    #[test]
    fn cancellation_invalid_input_and_damaged_settings_never_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("speedqx.json");
        for keys in ["", "q\n", "0\n", "3\n", "3\nq\n", "3\ninvalid\n3\n"] {
            assert_eq!(menu(&file, false, keys).unwrap(), Outcome::Quit);
            assert!(!file.exists());
        }
        for contents in [
            "{broken",
            r#"{"version":99,"mlab_consent":true}"#,
            r#"{"version":1,"mlab_consent":"yes"}"#,
        ] {
            fs::write(&file, contents).unwrap();
            assert_eq!(
                menu(&file, false, "1\n").unwrap(),
                Outcome::Test {
                    deep: false,
                    mlab_consent: false
                }
            );
            assert_eq!(fs::read_to_string(&file).unwrap(), contents);
        }
        assert!(menu(dir.path(), false, "3\n2\n1\n").is_err());
    }

    #[test]
    fn small_terminal_keeps_options_and_disclosure_visible() {
        for page in [
            Page::start(false),
            Page::start(true),
            Page::configure(false, false),
        ] {
            let mut out = Vec::new();
            page.plain("0\n".as_bytes(), &mut out).unwrap();
            let text = String::from_utf8(out).unwrap();
            assert!(text.trim_start().lines().count() <= 9, "{text}");
            assert!(text.lines().all(|line| line.len() <= 32), "{text}");
            if page.back.is_some() {
                assert!(text.contains("M-Lab publishes your IP address"));
                assert!(text.contains("test results"));
            } else {
                for label in [
                    "Quick",
                    "Deep",
                    "Configure",
                    "90 sec / 5 GB",
                    "10 min / 20 GB",
                ] {
                    assert!(text.contains(label), "{text}");
                }
            }
        }
    }
}
