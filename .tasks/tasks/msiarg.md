The published Global MSI updater in 4.1.0 quotes the entire Windows Installer property when the registered path contains a space. Windows displays its usage dialog while the updater waits. 4.1.1 contains the same argument construction. Opening the matching MSI directly completes the upgrade.

## Verification
- [x] Reproduce the usage dialog with the published Global MSI updater and identify the malformed argument.
- [x] Check the raw Windows command line and run the corrected updater with default and custom installation folders.
- [x] Verify the direct public 4.1.0 to 4.1.1 MSI upgrade and both installed file hashes.
- [ ] Publish the corrected executable in a subsequent release.

## Status
[PR #57](https://github.com/QubeTX/qube-network-diagnostics/pull/57) contains the correction. Version 4.1.1 remains available with the [verified direct MSI procedure](https://reports.qubetx.com/docs/nd300/installation/#updates-and-repairs).

## Activity
- 2026-12-02 — Codex captured the [actual Windows Installer usage dialog](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46823798248) before an MSI transaction had started. The public matrix's original Global MSI upgrade remains affected.
- 2026-12-02 — Codex verified the public direct upgrade and tested the corrected updater from a55dc78282816b368021e47ad8a227b085cfc653 as a 4.1.0 client against the public 4.1.1 package. Both default and custom paths retained the registered MSI and both executables matched the published archive. [Three native Windows cases](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/46825461140).
