TT;DR: Show measured Internet ping in routine network checks and let technicians see exceptions and measurements before opening detailed evidence.

## Why
The healthy latency verdict hid the value already measured. The technician workspace repeated serialized field paths and status messages, making it hard to compare devices or destinations and separate current probes from operating-system inventory.

## Verification
- [x] Default and fast reports show measured ping, with honest missing and partial results.
- [x] Compact and wide terminals, scrollback, raw evidence, contextual guides and the offline command work from their normal entry points.
- [ ] Cross-platform candidate checks pass at the release revision.

## Status
4.1.1 passed local release checks. Cross-platform candidate qualification is pending. The website update is in [PR #31](https://github.com/QubeTX/qube-machine-report-homepage/pull/31).

## Activity
- 2026-12-01 — Codex verified measured ping on Windows in fast and speed-enabled reports. The native terminal passed resize, guide, raw evidence, keyboard, cancellation and settings checks. Rust 1.97 passed all-target Clippy and tests, including 424 library tests. All four Windows installers built. The website build, lint and installer wrapper fixtures passed.
- 2026-12-01 — Codex implemented the ping readout and coordinated grouped core and deep output, optional guides, keyboard navigation and printed report coverage.
