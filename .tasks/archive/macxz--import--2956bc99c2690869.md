# Task #macxz

Imported from Completed

- [x] **Fix macOS startup without Homebrew XZ** - 4.1.5 Mac archives and native launches verified, all 32 assets published, and installation guide deployed (owner codex) (done 2026-12-05) #macxz

# Mac startup without Homebrew XZ

## Verification
- [x] Inspect both 4.1.4 archives and both commands for the reported Homebrew dependency.
- [x] Qualify the corrected archives on both native architectures.
- [x] Verify the public release and website.

## Status
Both publicly downloaded Mac archives passed checksums, dependency inspection, Gatekeeper assessment and version checks on their native architectures.

## Activity
- 2026-12-05 — Verified both published archive checksums and found Homebrew liblzma references in all four binaries. Added dependency checks for both Homebrew prefixes. (agent: codex)
- 2026-12-05 — [PR #65](https://github.com/QubeTX/qube-network-diagnostics/pull/65) merged at `cd526ed23888e52a9ef7e6646844e07543b7aba9`. [Full main CI](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47455182736), [native Apple qualification](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47455182844) and [crate publication](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47456259362) passed for the release. (agent: codex)
- 2026-12-05 — Both native public-download jobs in the [tagged release](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47456620501) passed. Independently downloaded and checksum-verified both archives. Mach-O dependency lists for all four executables contained only macOS system paths. The live shell wrapper also verified both commands in an isolated Linux installation. (agent: codex)
- 2026-12-05 — The [release workflow](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47456620501) verified the 32 assets, checksums and source attestations. [Website PR #36](https://github.com/QubeTX/qube-machine-report-homepage/pull/36) deployed as `20080082c64fe40d4f63dcd5032dbc5ab92f2880`. Verified the live Mac repair guidance and the source revision. (agent: codex)
