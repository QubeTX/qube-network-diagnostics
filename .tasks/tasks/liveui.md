TT;DR: Open live technician results from nd300 -t, retain measured evidence, and make installer progress and completion verifiable.

## Why
The technician report truncates wide values and long tables. A technician-stage timeout drops completed deep findings. Missing probes can appear as measured losses. Windows MSI 4.0.2 succeeded after a recorded 278 seconds without action-level evidence.

## Verification
- [x] Structured and text fixtures distinguish measured and unavailable data
- [ ] Fullscreen, split-pane, resized and redirected runs preserve navigation and exit behavior
- [ ] Windows paired verification and disposable installer timing checks
- [ ] Cross-platform candidate tests and user-facing documentation

## Status
CLI and website changes are implemented on branches off 8b59a7d and b913967. Windows diagnostics and wrapper fixtures passed locally. Candidate qualification covers native terminals, SSH and disposable installers. The topology consistency work relates to #top.

## Activity
- 2026-12-01 — codex verified Windows debug/release PTY input, resize, cancellation and printing a completed report. Both rebuilt MSI databases carry the secure custom directory. Linux Clippy and tests passed for 73184fc in CI run 46787229240; the native candidate and installer qualification are tracked by CLI PR #54.
- 2026-12-01 — codex verified redirected technician JSON and plain output on Windows, built four candidate installers, and validated 24 website wrapper cases. Website candidate PR: QubeTX/qube-machine-report-homepage#30.
- 2026-12-01 — codex started implementation and isolated both repositories from existing work.
