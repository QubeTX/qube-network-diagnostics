TT;DR: Reduce waiting and duplicate work on Windows and Linux without shortening diagnostic samples. Ship the result and upgrade the existing Windows installation.

## Why
The previous native radio work targeted macOS. This PC uses a Core Ultra 7 155H and the Global MSI. A 4.2.0 technician scan spent about 19 seconds before starting the sustained probes.

## Scope and impact
Improve technician scheduling and socket inventory, preserve the core verdicts, sample counts, path safeguards, speed methodology, and installer ownership. Keep the workload portable across supported CPUs. Network repair and device settings are out of scope.

## Acceptance
Compare three alternating pairs of 4.2.0 and candidate release scans on this PC. Inspect the JSON coverage and probe evidence. Exercise the socket code on native Windows and Linux. Require exact release evidence and a verified installation.

## Verification
- [ ] Windows timing and diagnostic coverage recorded, with no shortened measurement windows.
- [ ] Local checks and PR checks pass including native Linux and Windows.
- [ ] Exact main CI and Apple qualification, crates.io, release files, homepage and workstation verified.

## Evidence
- Base f77648e811c4ffba88a94cf7cb0604bfa4b0de5d. The manual Apple preflight [49075334355](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49075334355) passed on both architectures and skipped publication.

## Status
Active. Validating the second candidate against installed 4.2.0.

## Activity
- 2026-12-13 — Pulled main, preserved existing work, confirmed Global MSI ownership and started Windows measurements. (agent: codex)
- 2026-12-13 — The first scheduling change alone made little difference. Section timings showed latency finished at 5.59 s, ports at 10.43 s and driver lookup took 5.69 s. Cancel remaining endpoint work on success and take driver enrichment off the critical path. (agent: codex)
- 2026-12-13 — Windows Rust 1.97 passed formatting, strict Clippy, 432 library and five CLI tests, release build, package inspection and dry-run publish. The native loopback test verified both stream endpoints, the listening process and TCP counts. The Linux fixture passed. Policy tests (65), actionlint, ShellCheck and dist plan passed. Audit reported two existing maintenance warnings. Website preview PR #40 passed. (agent: codex)
