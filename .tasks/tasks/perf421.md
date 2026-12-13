TT;DR: Reduce waiting and duplicate work on Windows and Linux without shortening diagnostic samples. Ship the result and upgrade the existing Windows installation.

## Why
The previous native radio work targeted macOS. This PC uses a Core Ultra 7 155H and the Global MSI. A 4.2.0 technician scan spent about 19 seconds before starting the sustained probes.

## Scope and impact
Improve technician scheduling and socket inventory, preserve the core verdicts, sample counts, path safeguards, speed methodology, and installer ownership. Keep the workload portable across supported CPUs. Network repair and device settings are out of scope.

## Acceptance
Compare three alternating pairs of 4.2.0 and candidate release scans on this PC. Inspect the JSON coverage and probe evidence. Exercise the socket code on native Windows and Linux. Require exact release evidence and a verified installation.

## Verification
- [x] Windows timing and diagnostic coverage recorded, with no shortened measurement windows.
- [x] Local checks and PR checks pass including native Linux and Windows.
- [ ] Exact main CI and Apple qualification, crates.io, release files, homepage and workstation verified.

## Evidence
- Base f77648e811c4ffba88a94cf7cb0604bfa4b0de5d. The manual Apple preflight [49075334355](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49075334355) passed on both architectures and skipped publication.

### Windows comparison
Windows 11 x64, Core Ultra 7 155H, Wi-Fi. Three alternating pairs per mode, installed 4.2.0 then Rust 1.97 release build from 7a243e11a16956080508c44d65b808b4703dff6f. Timed process launch through JSON completion with a monotonic clock. Both used --fast. Background work and network variability affect these samples.

| Invocation | 4.2.0 seconds | Candidate seconds | Median change |
| --- | --- | --- | --- |
| nd300 --fast --json | 10.369, 10.471, 10.369 | 5.167, 5.273, 5.204 | 49.8% less time |
| nd300 -t --fast --json | 54.028, 54.483, 52.381 | 41.857, 39.400, 38.842 | 27.1% less time |

Core-only verdicts matched, with six probes per latency target. All technician JSON key sets matched. All six reported Wi-Fi, driver data, socket owners, route and path MTU, with no unfinished or interrupted sections. All sent 30 packets per target across three targets. The first candidate missed one reply and the second baseline reported a gateway warning. No bandwidth or Linux timing claim follows from this comparison. Raw endpoint data is excluded.

## Status
Active. The 4.2.1 crate shipped, but Windows packaging failed before the GitHub release. Publish 4.2.2 with the same diagnostic code and a tested ZIP reader. Preserve the original tag.

## Activity
- 2026-12-13 — Pulled main, preserved existing work, confirmed Global MSI ownership and started Windows measurements. (agent: codex)
- 2026-12-13 — The first scheduling change alone made little difference. Section timings showed latency finished at 5.59 s, ports at 10.43 s and driver lookup took 5.69 s. Cancel remaining endpoint work on success and take driver enrichment off the critical path. (agent: codex)
- 2026-12-13 — Windows Rust 1.97 passed formatting, strict Clippy, 432 library and five CLI tests, release build, package inspection and dry-run publish. The native loopback test verified both stream endpoints, the listening process and TCP counts. The Linux fixture passed. Policy tests (65), actionlint, ShellCheck and dist plan passed. Audit reported two existing maintenance warnings. Website preview PR #40 passed. (agent: codex)
- 2026-12-13 — Verified the paired Windows runs and all four local MSI/EXE builds. Five Windows installer fixture scripts passed. Clean locked package and dry-run publish passed again after commit. (agent: codex)
- 2026-12-13 — Verified the terminal on Windows including keyboard input, resize, interruption, export and settings. PR head 7a243e11a16956080508c44d65b808b4703dff6f passed [CI](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407710), [Windows installer matrix](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407629), [native Apple builds](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407695) and [trace parity](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407678). The [Linux suite](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407710/job/150961960869) passed the real loopback test. An Intel runner DNS failure fetching Rust and an SSH Help timeout both cleared on the same revision. The [SSH retry](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49076407710/job/150968455353) passed without relaxing the test. The PR and merged tree IDs match. (agent: codex)
- 2026-12-13 — [PR #69](https://github.com/QubeTX/qube-network-diagnostics/pull/69) merged as a257f8209cb1416204b5e5134eb14f3daff469c9. [CI](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49079010992) passed including SSH, along with [manual preflight](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49079031549), [Apple qualification](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49079010966), [parity](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49079010940) and [crate publication](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49079767349). The isolated locked install matched the source SHA and both commands returned 4.2.1. (agent: codex)
- 2026-12-13 — [Windows release job](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/49080208679/job/150973391269) exited 127 before the Rust build. Windows Server 2022 image 20261207.389.1 lacked unzip. The archive download and pinned checksum passed. Replaced that dependency with isolated Python ZIP extraction after the same digest verification. Added a Windows candidate check on the release runner family. (agent: codex)
- 2026-12-13 — 4.2.2 passed the live pinned ZIP installation in Git Bash and the tampering test. All four installers, 437 Rust tests, strict Clippy, formatting, audit, dist plan, workflow lint, shell checks and 65 policy tests passed. The release tool now triggers Windows qualification when edited. The homepage preview tracks the new patch. (agent: codex)
