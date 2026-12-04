# Corporate MSI upgrades from 3.4.0

## Verification
- [x] Compare the published updater in a default folder, a custom folder, a separate PATH copy and with a held file.
- [x] Verify the candidate keeps both commands in the registered custom folder, respects explicit locations and refuses unproven destinations.
- [ ] Verify delivery and the workstation installation.

## Status
The published default installation updated. A separate 3.4.0 copy produced the reported message after both installed programs updated. An implicit major upgrade from a custom folder targeted the default folder. A denied file replacement produced MSI error 1603.

## Activity
- 2026-12-03 — Captured the [published Windows scenarios](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47240434083) and prepared a same-edition destination check. (agent: codex)
- 2026-12-03 — The [native candidate probe](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47241116528) verified implicit default and custom upgrades, an explicit destination, and refusal of conflicting ownership. The packaged installer also has a permanent 3.4.0 open-image regression case. (agent: codex)
- 2026-12-03 — [Secure Repair logs](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47242044162) recorded missing source error 1316 under the updater's temporary filename. The identical public MSI repaired successfully with the recorded name. Both channels now stage their canonical asset names and the repair matrix removes the temporary source before repair. (agent: codex)
