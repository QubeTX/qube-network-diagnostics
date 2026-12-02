//! Shared ping invocation and output parsing.
//!
//! The same ping command construction and reply/loss parsing used to live in
//! three places (`gateway`, `latency`, `bufferbloat`) with slight drift. This
//! module is the single home: build args per platform, run with a budget
//! sized to the probe count, and parse replies into [`PingStats`].

use serde::Serialize;

use super::util;

/// Whether packet accounting is trustworthy. An unavailable utility is not a
/// failed network probe; only a complete, parsed burst supports a loss verdict.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PingEvidence {
    Complete,
    Incomplete,
    TimedOut,
    ToolUnavailable,
    Unparseable,
    ExecutionFailed,
}

impl PingEvidence {
    pub fn description(self) -> &'static str {
        match self {
            Self::Complete => "Complete probe",
            Self::Incomplete => "Incomplete probe; loss unavailable",
            Self::TimedOut => "Probe timed out; loss unavailable",
            Self::ToolUnavailable => "Ping utility unavailable",
            Self::Unparseable => "Ping output unrecognized; loss unavailable",
            Self::ExecutionFailed => "Ping could not run; loss unavailable",
        }
    }
}

/// Parsed result of one ping burst.
#[derive(Debug, Clone)]
pub struct PingStats {
    pub requested: u32,
    /// Actual packet counts reported by the utility, never the requested count.
    pub sent: Option<u32>,
    pub replies: Option<u32>,
    pub evidence: PingEvidence,
    /// Round-trip times of the replies that came back, in milliseconds.
    pub times_ms: Vec<f64>,
    /// Loss derived only from complete, consistent transmitted/reply accounting.
    pub packet_loss_pct: Option<f64>,
}

impl PingStats {
    pub fn unavailable(requested: u32, evidence: PingEvidence) -> Self {
        Self {
            requested,
            sent: None,
            replies: None,
            evidence,
            times_ms: Vec::new(),
            packet_loss_pct: None,
        }
    }

    pub fn received(&self) -> u32 {
        self.times_ms.len() as u32
    }

    /// Positive replies remain useful even in a partial run; absence of replies
    /// proves failed reachability only when the entire burst is accounted for.
    pub fn reachable(&self) -> Option<bool> {
        if self.received() > 0 {
            Some(true)
        } else if self.evidence == PingEvidence::Complete {
            Some(false)
        } else {
            None
        }
    }

    pub fn avg_ms(&self) -> Option<f64> {
        if self.times_ms.is_empty() {
            None
        } else {
            Some(self.times_ms.iter().sum::<f64>() / self.times_ms.len() as f64)
        }
    }

    pub fn min_ms(&self) -> Option<f64> {
        self.times_ms.iter().cloned().reduce(f64::min)
    }

    pub fn max_ms(&self) -> Option<f64> {
        self.times_ms.iter().cloned().reduce(f64::max)
    }

    /// Average of absolute differences between consecutive replies — the same
    /// jitter definition the latency module has always reported.
    pub fn jitter_ms(&self) -> Option<f64> {
        if self.times_ms.len() > 1 {
            let diffs: Vec<f64> = self
                .times_ms
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .collect();
            Some(diffs.iter().sum::<f64>() / diffs.len() as f64)
        } else {
            None
        }
    }

    /// Combine two bursts against the same target (e.g. a confirmation burst
    /// after a fully-lost first burst). Loss is recomputed from the combined
    /// counts.
    pub fn merged_with(mut self, other: PingStats) -> PingStats {
        self.requested += other.requested;
        // In incomplete results these are the counts actually accounted for,
        // rather than invented counts for the unavailable burst.
        self.sent = sum_known_counts(self.sent, other.sent);
        self.replies = sum_known_counts(self.replies, other.replies);
        self.times_ms.extend(other.times_ms);
        self.evidence = if self.evidence == PingEvidence::Complete
            && other.evidence == PingEvidence::Complete
        {
            PingEvidence::Complete
        } else {
            PingEvidence::Incomplete
        };
        self.packet_loss_pct = if self.evidence == PingEvidence::Complete {
            loss_from_counts(self.sent, self.replies)
        } else {
            None
        };
        self
    }
}

/// Platform-specific ping arguments for `count` probes with a 2s per-reply
/// timeout. Moved verbatim from the latency module.
pub fn ping_args(host: &str, count: u32) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![
            "-n".to_string(),
            count.to_string(),
            "-w".to_string(),
            "2000".to_string(),
            host.to_string(),
        ]
    }

    #[cfg(target_os = "macos")]
    {
        vec![
            "-c".to_string(),
            count.to_string(),
            "-W".to_string(),
            "2000".to_string(),
            host.to_string(),
        ]
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        vec![
            "-c".to_string(),
            count.to_string(),
            "-W".to_string(),
            "2".to_string(),
            host.to_string(),
        ]
    }
}

/// Run a ping burst of `count` probes against `host`.
///
/// Nonzero exits with a valid zero-reply summary remain real measurements.
/// Process errors and deadlines retain their own evidence and never become loss.
pub async fn run_ping(host: &str, count: u32) -> PingStats {
    let mut cmd = crate::platform::system_command("ping");
    cmd.args(ping_args(host, count));
    run_command(cmd, count, util::ping_budget(count)).await
}

async fn run_command(
    mut cmd: tokio::process::Command,
    count: u32,
    budget: std::time::Duration,
) -> PingStats {
    use tokio::io::AsyncReadExt;

    // Cancellation also drops this future, killing its owned child.
    cmd.kill_on_drop(true);
    cmd.stdout(std::process::Stdio::piped());
    cmd.stderr(std::process::Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(error) => {
            return PingStats::unavailable(
                count,
                if error.kind() == std::io::ErrorKind::NotFound {
                    PingEvidence::ToolUnavailable
                } else {
                    PingEvidence::ExecutionFailed
                },
            );
        }
    };
    let Some(mut stdout) = child.stdout.take() else {
        let _ = child.kill().await;
        let _ = child.wait().await;
        return PingStats::unavailable(count, PingEvidence::ExecutionFailed);
    };
    let mut output = Vec::new();
    let completed = tokio::time::timeout(budget, async {
        tokio::join!(child.wait(), stdout.read_to_end(&mut output))
    })
    .await;
    match completed {
        Ok((Ok(status), Ok(_))) => {
            let mut stats = parse_ping(&String::from_utf8_lossy(&output), count);
            if !status.success() && stats.evidence == PingEvidence::Unparseable {
                stats.evidence = PingEvidence::ExecutionFailed;
            }
            stats
        }
        outcome => {
            // Retain any real replies/accounting read before the deadline,
            // but never derive a completed loss rate from an unfinished run.
            let _ = child.kill().await;
            let _ = child.wait().await;
            let mut stats = parse_ping(&String::from_utf8_lossy(&output), count);
            stats.evidence = if outcome.is_err() {
                PingEvidence::TimedOut
            } else {
                PingEvidence::ExecutionFailed
            };
            stats.packet_loss_pct = None;
            stats
        }
    }
}

/// Parse a ping transcript into [`PingStats`].
///
/// Reply times come from `time=`/`time<` markers (Windows/Linux/macOS).
/// Loss requires a complete summary whose actual reply count matches parsed
/// echo responses; requested probe counts never substitute for transmitted ones.
pub fn parse_ping(stdout: &str, requested: u32) -> PingStats {
    let mut times: Vec<f64> = Vec::new();
    let mut counts = None;

    for line in stdout.lines() {
        if let Some(time) = extract_time(line) {
            times.push(time);
        }
        counts = counts.or_else(|| extract_counts(line));
    }
    let (sent, replies) = counts.map_or((None, None), |(s, r)| (Some(s), Some(r)));
    let evidence = match counts {
        Some((s, r)) if s > 0 && r <= s && r as usize == times.len() => {
            if s == requested {
                PingEvidence::Complete
            } else {
                PingEvidence::Incomplete
            }
        }
        Some(_) => PingEvidence::Unparseable,
        None if !times.is_empty() => PingEvidence::Incomplete,
        None => PingEvidence::Unparseable,
    };
    let packet_loss_pct = if evidence == PingEvidence::Complete {
        loss_from_counts(sent, replies)
    } else {
        None
    };

    PingStats {
        sent,
        requested,
        replies,
        evidence,
        times_ms: times,
        packet_loss_pct,
    }
}

fn extract_time(line: &str) -> Option<f64> {
    // "time=1.23ms" or "time=1ms" or "time<1ms"
    if let Some(pos) = line.find("time=") {
        let after = &line[pos + 5..];
        let num: String = after
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        return num.parse().ok();
    }
    if let Some(pos) = line.find("time<") {
        let after = &line[pos + 5..];
        let num: String = after
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        return num.parse().ok();
    }
    None
}

fn loss_from_counts(sent: Option<u32>, replies: Option<u32>) -> Option<f64> {
    let (sent, replies) = sent.zip(replies)?;
    (sent > 0 && replies <= sent).then(|| (sent - replies) as f64 / sent as f64 * 100.0)
}

fn sum_known_counts(first: Option<u32>, second: Option<u32>) -> Option<u32> {
    match (first, second) {
        (Some(a), Some(b)) => Some(a + b),
        (Some(value), None) | (None, Some(value)) => Some(value),
        _ => None,
    }
}

fn extract_counts(line: &str) -> Option<(u32, u32)> {
    if let Some(after) = line.split_once("Sent = ").map(|(_, s)| s) {
        let sent = after.split(',').next()?.trim().parse().ok()?;
        let received = after
            .split_once("Received = ")?
            .1
            .split(',')
            .next()?
            .trim()
            .parse()
            .ok()?;
        return Some((sent, received));
    }
    let (sent, after) = line.split_once(" packets transmitted,")?;
    let sent = sent.trim().parse().ok()?;
    let received = after.split_whitespace().next()?.parse().ok()?;
    Some((sent, received))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "macos")]
    fn macos_ping_timeout_uses_milliseconds() {
        assert_eq!(
            ping_args("1.1.1.1", 4),
            vec!["-c", "4", "-W", "2000", "1.1.1.1"]
        );
    }

    #[test]
    #[cfg(all(unix, not(target_os = "macos")))]
    fn linux_ping_timeout_uses_seconds() {
        assert_eq!(
            ping_args("1.1.1.1", 4),
            vec!["-c", "4", "-W", "2", "1.1.1.1"]
        );
    }

    #[test]
    #[cfg(windows)]
    fn windows_ping_timeout_uses_milliseconds() {
        assert_eq!(
            ping_args("1.1.1.1", 4),
            vec!["-n", "4", "-w", "2000", "1.1.1.1"]
        );
    }

    const WINDOWS_TRANSCRIPT: &str = "\
Pinging 1.1.1.1 with 32 bytes of data:
Reply from 1.1.1.1: bytes=32 time=12ms TTL=58
Reply from 1.1.1.1: bytes=32 time=11ms TTL=58
Reply from 1.1.1.1: bytes=32 time=14ms TTL=58
Request timed out.

Ping statistics for 1.1.1.1:
    Packets: Sent = 4, Received = 3, Lost = 1 (25% loss),
Approximate round trip times in milli-seconds:
    Minimum = 11ms, Maximum = 14ms, Average = 12ms";

    const LINUX_TRANSCRIPT: &str = "\
PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.
64 bytes from 1.1.1.1: icmp_seq=1 ttl=58 time=12.3 ms
64 bytes from 1.1.1.1: icmp_seq=2 ttl=58 time=11.8 ms
64 bytes from 1.1.1.1: icmp_seq=4 ttl=58 time=13.1 ms

--- 1.1.1.1 ping statistics ---
4 packets transmitted, 3 received, 25% packet loss, time 3004ms
rtt min/avg/max/mdev = 11.800/12.400/13.100/0.535 ms";

    const MACOS_TRANSCRIPT: &str = "\
PING 1.1.1.1 (1.1.1.1): 56 data bytes
64 bytes from 1.1.1.1: icmp_seq=0 ttl=58 time=12.345 ms
64 bytes from 1.1.1.1: icmp_seq=1 ttl=58 time=11.872 ms

--- 1.1.1.1 ping statistics ---
2 packets transmitted, 2 packets received, 0.0% packet loss
round-trip min/avg/max/stddev = 11.872/12.108/12.345/0.236 ms";

    #[test]
    fn parses_windows_transcript() {
        let stats = parse_ping(WINDOWS_TRANSCRIPT, 4);
        assert_eq!(stats.received(), 3);
        assert_eq!(stats.packet_loss_pct, Some(25.0));
        assert_eq!(stats.sent, Some(4));
        assert_eq!(stats.evidence, PingEvidence::Complete);
        assert_eq!(stats.min_ms(), Some(11.0));
        assert_eq!(stats.max_ms(), Some(14.0));
    }

    #[test]
    fn parses_linux_transcript() {
        let stats = parse_ping(LINUX_TRANSCRIPT, 4);
        assert_eq!(stats.received(), 3);
        assert_eq!(stats.packet_loss_pct, Some(25.0));
        assert!((stats.avg_ms().unwrap() - 12.4).abs() < 0.01);
    }

    #[test]
    fn parses_macos_transcript() {
        let stats = parse_ping(MACOS_TRANSCRIPT, 2);
        assert_eq!(stats.received(), 2);
        assert_eq!(stats.packet_loss_pct, Some(0.0));
        assert!(stats.jitter_ms().unwrap() > 0.0);
    }

    #[test]
    fn timeout_messages_without_accounting_do_not_fabricate_loss() {
        let stats = parse_ping("Request timed out.\nRequest timed out.", 2);
        assert_eq!(stats.received(), 0);
        assert!(stats.avg_ms().is_none());
        assert_eq!(stats.packet_loss_pct, None);
        assert_eq!(stats.sent, None);
        assert_eq!(stats.evidence, PingEvidence::Unparseable);
    }

    #[test]
    fn sub_millisecond_reply_parses() {
        let stats = parse_ping("Reply from 192.168.1.1: bytes=32 time<1ms TTL=64", 1);
        assert_eq!(stats.received(), 1);
        assert_eq!(stats.times_ms[0], 1.0);
    }

    #[test]
    fn merged_bursts_recompute_loss() {
        let first = parse_ping("3 packets transmitted, 0 received, 100% packet loss", 3);
        let second = parse_ping("64 bytes from 1.1.1.1: icmp_seq=1 ttl=58 time=10.0 ms\n3 packets transmitted, 1 received, 66.7% packet loss", 3);
        let merged = first.merged_with(second);
        assert_eq!(merged.sent, Some(6));
        assert_eq!(merged.received(), 1);
        assert!((merged.packet_loss_pct.unwrap() - 83.333).abs() < 0.01);
    }

    #[test]
    fn complete_zero_reply_summary_is_real_loss() {
        let stats = parse_ping(
            "4 packets transmitted, 0 packets received, 100.0% packet loss",
            4,
        );
        assert_eq!(stats.evidence, PingEvidence::Complete);
        assert_eq!(stats.sent, Some(4));
        assert_eq!(stats.replies, Some(0));
        assert_eq!(stats.packet_loss_pct, Some(100.0));
    }

    #[test]
    fn interrupted_summary_retains_actual_counts_without_loss_verdict() {
        let stats = parse_ping("2 packets transmitted, 0 received, 100% packet loss", 30);
        assert_eq!(stats.sent, Some(2));
        assert_eq!(stats.evidence, PingEvidence::Incomplete);
        assert_eq!(stats.packet_loss_pct, None);
    }

    #[test]
    fn icmp_error_received_counter_does_not_become_echo_success() {
        let stats = parse_ping("Reply from 192.0.2.1: Destination host unreachable.\nPackets: Sent = 4, Received = 4, Lost = 0 (0% loss)", 4);
        assert_eq!(stats.evidence, PingEvidence::Unparseable);
        assert_eq!(stats.received(), 0);
        assert_eq!(stats.packet_loss_pct, None);
    }

    #[test]
    fn unknown_burst_cannot_turn_confirmed_loss_into_repair_evidence() {
        let known = parse_ping("3 packets transmitted, 0 received, 100% packet loss", 3);
        let merged = known.merged_with(PingStats::unavailable(3, PingEvidence::TimedOut));
        assert_eq!(merged.evidence, PingEvidence::Incomplete);
        assert_eq!(merged.sent, Some(3));
        assert_eq!(merged.replies, Some(0));
        assert_eq!(merged.packet_loss_pct, None);
    }

    #[tokio::test]
    async fn command_deadline_is_distinct_from_no_replies() {
        #[cfg(windows)]
        let cmd = {
            let mut cmd = tokio::process::Command::new("ping");
            cmd.args(["-n", "4", "127.0.0.1"]);
            cmd
        };
        #[cfg(unix)]
        let cmd = {
            let mut cmd = tokio::process::Command::new("sleep");
            cmd.arg("2");
            cmd
        };
        let stats = run_command(cmd, 4, std::time::Duration::from_millis(20)).await;
        assert_eq!(stats.evidence, PingEvidence::TimedOut);
        assert_eq!(stats.packet_loss_pct, None);
    }

    #[tokio::test]
    async fn missing_utility_is_distinct_from_real_loss() {
        let stats = run_command(
            tokio::process::Command::new("nd300-missing-ping-test"),
            3,
            std::time::Duration::from_secs(1),
        )
        .await;
        assert_eq!(stats.evidence, PingEvidence::ToolUnavailable);
        assert_eq!(stats.packet_loss_pct, None);
        assert_eq!(stats.sent, None);
    }

    #[tokio::test]
    async fn nonzero_exit_with_transmitted_packets_is_still_measurement() {
        #[cfg(windows)]
        let cmd = {
            let mut cmd = tokio::process::Command::new("cmd");
            cmd.args([
                "/C",
                "echo 3 packets transmitted, 0 received, 100% packet loss & exit /b 1",
            ]);
            cmd
        };
        #[cfg(unix)]
        let cmd = {
            let mut cmd = tokio::process::Command::new("sh");
            cmd.args([
                "-c",
                "printf '3 packets transmitted, 0 received, 100%% packet loss\\n'; exit 1",
            ]);
            cmd
        };
        let stats = run_command(cmd, 3, std::time::Duration::from_secs(1)).await;
        assert_eq!(stats.evidence, PingEvidence::Complete);
        assert_eq!(stats.packet_loss_pct, Some(100.0));
    }
}
