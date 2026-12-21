# Task #scanui

Imported from Completed

- [x] **Make network readings scannable** - measured ping, grouped technician findings and optional interpretation guides (owner codex) (done 2026-12-01) #scanui

TT;DR: Show measured Internet ping in routine network checks and let technicians see exceptions and measurements before opening detailed evidence.

## Why
The healthy latency verdict hid the value already measured. The technician workspace repeated serialized field paths and status messages, making it hard to compare devices or destinations and separate current probes from operating-system inventory.

## Verification
- [x] Default and fast reports show measured ping, with honest missing and partial results.
- [x] Compact and wide terminals, scrollback, raw evidence, contextual guides and the offline command work from their normal entry points.
- [x] Cross-platform candidate checks pass at the release revision.

## Status
Released in [ND-300 4.1.1](https://github.com/QubeTX/qube-network-diagnostics/releases/tag/v4.1.1). The [public reading guide](https://reports.qubetx.com/docs/nd300/diagnostics/) and command reference describe the published binary.

## Activity
- 2026-12-01 — Codex verified the [public website deployment](https://github.com/QubeTX/qube-machine-report-homepage/pull/31) at 3bccc091ea24e1d1d90c5a8951f08a81facbfd99. The production product, command reference and reading guide served the updated content.
- 2026-12-01 — Codex verified all 32 public downloads, their SHA-256 digests and attestations for 1699e5607d4654393fb55bd3d756cf156b289107. The [release workflow](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46813977810) passed both macOS compatibility upgrades. Both binaries installed from crates.io reported 4.1.1.
- 2026-12-01 — Codex verified full [main CI](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46811481839) and [Apple qualification](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46811481686) at 1699e5607d4654393fb55bd3d756cf156b289107. The [candidate](https://github.com/QubeTX/qube-network-diagnostics/pull/55) passed native keyboard, resize, and SSH checks and the [Windows installer matrix](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46809310058).
- 2026-12-01 — Codex verified measured ping on Windows in fast and speed-enabled reports. The native terminal passed resize, guide, raw evidence, keyboard, cancellation and settings checks. Rust 1.97 passed all-target Clippy and tests, including 424 library tests. All four Windows installers built. The website build, lint and installer wrapper fixtures passed.
- 2026-12-01 — Codex implemented the ping readout and coordinated grouped core and deep output, optional guides, keyboard navigation and printed report coverage.
