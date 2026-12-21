# Task #key412

Imported from Completed

- [x] **Ship technician shortcut and reading-guide fixes** - make available actions visible, package the Unix guide, and verify the public release and workstation upgrade (owner codex) (done 2026-12-03) #key412

# Technician shortcuts and offline manual

## Verification
- [x] Check raw evidence and print availability, uppercase and lowercase keys, terminal restoration and the generated reading guide.
- [x] Verify the published crate, all 32 public assets and the production website.
- [x] Complete the Global MSI upgrade on the workstation and verify both installed binaries.

## Status
The public 4.1.2 release and the workstation upgrade are verified. The registered Global MSI and both commands in Program Files report 4.1.2.

## Activity
- 2026-12-02 — Confirmed the behavior in published binaries on Windows, Linux, Intel macOS and Apple Silicon macOS. Began the release requested by Emmett. (agent: codex)
- 2026-12-02 — Rust formatting, Clippy, all-target tests, four installer builds, package dry run and a native Windows terminal test passed. Checked the generated manual includes all eight topics. (agent: codex)

- 2026-12-02 — [Main CI, attempt 2](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46858547345) passed at 6891ce71c5b35c649b89382ad7c217b92da54547. Native Windows, Intel Mac, Apple Silicon and Linux terminal tests exercised Raw and Print. Linux read the installed nd300-explain(1) page. The first main Windows test run timed out on two delayed-delete fixtures, which passed locally and on the hosted retry. (agent: codex)
- 2026-12-02 — [Crate publication](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46861278949) completed. Installed the exact published crate to an isolated directory and verified both version strings. Independently downloaded [all 32 assets](https://github.com/QubeTX/qube-network-diagnostics/releases/tag/v4.1.2), checked their digests and attestations against the tag commit, and compared all six archived copies of the reading manual with the source. (agent: codex)
- 2026-12-02 — [Website deployment](https://github.com/QubeTX/qube-machine-report-homepage/pull/33) at 92b5c96f364d1dfd17a301f20bee33f908c3c518 passed. Verified the public ND-300 page, version fallback, command guide, installation instructions and source revision. (agent: codex)
- 2026-12-02 — The [release workflow](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46861658948) completed successfully at 6891ce71c5b35c649b89382ad7c217b92da54547, including both native macOS package lifecycle tests and both legacy compatibility upgrades. Hosted Apple Silicon capacity required retries. The workstation Global MSI returned 1602 while awaiting administrator approval. (agent: codex)
- 2026-12-03 — The matching public Global MSI upgraded the existing 4.1.1 installation. Both installed executables matched the SHA-256 of their respective entries in the [published Windows archive](https://github.com/QubeTX/qube-network-diagnostics/releases/tag/v4.1.2) at tag commit 6891ce71c5b35c649b89382ad7c217b92da54547. The installed ping guide and native terminal tests passed, including Raw, Print to terminal, resize, cancellation, and returning from settings. (agent: codex)
