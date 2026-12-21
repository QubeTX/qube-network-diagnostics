# Task #liveui

Imported from Completed

- [x] **Live ND-300 technician reports and reliable readings** - responsive reports, partial evidence, configuration and paired installer verification (owner codex) (done 2026-12-01) #liveui
  - [x] Preserve and qualify live readings and partial results
  - [x] Verify keyboard navigation, terminal sizing and saved settings
  - [x] Qualify installer timings and paired verification

TT;DR: Open live technician results from nd300 -t, retain measured evidence, and make installer progress and completion verifiable.

## Why
The technician report truncates wide values and long tables. A technician-stage timeout drops completed deep findings. Missing probes can appear as measured losses. Windows MSI 4.0.2 succeeded after a recorded 278 seconds without action-level evidence.

## Verification
- [x] Structured and text fixtures distinguish measured and unavailable data
- [x] Fullscreen, split-pane, resized and redirected runs preserve navigation and exit behavior
- [x] Windows paired verification and disposable installer timing checks
- [x] Cross-platform candidate tests and user-facing documentation

## Status
Completed on the candidate branch. [CLI PR #54](https://github.com/QubeTX/qube-network-diagnostics/pull/54) and [ND-300 website PR #30](https://github.com/QubeTX/qube-machine-report-homepage/pull/30) are open for review. Shared topology work and the outstanding fixture matrix are tracked in #top. The 278-second production installer pause remains unattributed.

## Activity
- 2026-12-01 — codex qualified CLI implementation `5b9c1eab2ae0046a457ab5df8f3cf29d4a3c703d`. All 53 applicable PR checks passed. [Native builds, tests, PTYs and Linux SSH](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46788580307) · [measurement parity](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46788580404) · [macOS package candidate](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46788580462).
- 2026-12-01 — codex verified both installed commands across ten Global and Corporate custom-path MSI cases. Fresh installs took 1.9 seconds, repairs 0.6–1.6 seconds and upgrades 1.2–3.6 seconds. All existing installation-channel lifecycle and rollback rows also passed. [Disposable Windows evidence](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46788580388)
- 2026-12-01 — codex verified 384 local Windows Rust tests, four local installer packages, an interactive completed report printed with p, and an advisory scan with zero reported vulnerabilities and two unmaintained-package warnings. The ND-300 website built and linted successfully, 24 wrapper fixtures passed, and the preview passed for commit `1cf8dd8`.
- 2026-12-01 — codex verified Windows debug/release PTY input, resize, cancellation and printing a completed report. Both rebuilt MSI databases carry the secure custom directory. Linux Clippy and tests passed for 73184fc in CI run 46787229240; the native candidate and installer qualification are tracked by CLI PR #54.
- 2026-12-01 — codex verified redirected technician JSON and plain output on Windows, built four candidate installers, and validated 24 website wrapper cases. Website candidate PR: QubeTX/qube-machine-report-homepage#30.
- 2026-12-01 — codex started implementation and isolated both repositories from existing work.
