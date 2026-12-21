# Task #msiarg

Imported from Completed

- [x] **Fix Windows MSI self-updates from paths with spaces** - publish verified MSI property quoting; direct recovery documented for affected clients (owner codex) (done 2026-12-02) #msiarg

The published Global MSI updater in 4.1.0 quotes the entire Windows Installer property when the registered path contains a space. Windows displays its usage dialog while the updater waits. 4.1.1 contains the same argument construction. Opening the matching MSI directly completes the upgrade.

## Verification
- [x] Reproduce the usage dialog with the published Global MSI updater and identify the malformed argument.
- [x] Check the raw Windows command line and run the corrected updater with default and custom installation folders.
- [x] Verify the direct public 4.1.0 to 4.1.1 MSI upgrade and both installed file hashes.
- [x] Publish the corrected executable in a subsequent release.

## Status
[ND-300 4.1.2](https://github.com/QubeTX/qube-network-diagnostics/releases/tag/v4.1.2) ships the corrected MSI updater. Existing 4.1.0 or 4.1.1 Global MSI clients can use the [direct MSI upgrade procedure](https://reports.qubetx.com/docs/nd300/installation/#updates-and-repairs).

## Activity
- 2026-12-02 — Codex captured the [actual Windows Installer usage dialog](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46823798248) before an MSI transaction had started. The public matrix's original Global MSI upgrade remains affected.
- 2026-12-02 — Codex verified the public direct upgrade and tested the corrected updater from a55dc78282816b368021e47ad8a227b085cfc653 as a 4.1.0 client against the public 4.1.1 package. Both default and custom paths retained the registered MSI and both executables matched the published archive. [Three native Windows cases](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46825461140).
- 2026-12-02 — Verified the public Windows binaries and installer checksums and attestations for the release at 6891ce71c5b35c649b89382ad7c217b92da54547. [Candidate Windows installer matrix](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46855580676). (agent: codex)
