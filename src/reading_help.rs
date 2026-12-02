//! Offline interpretation guides shared by the CLI and the technician workspace.
mod topics;
pub use topics::Guide;
use topics::GUIDES;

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
