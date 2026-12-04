# Corporate MSI upgrades from 3.4.0

## Verification
- [x] Compare the published updater in a default folder, a custom folder, a separate PATH copy and with a held file.
- [x] Verify the candidate keeps both commands in the registered custom folder, respects explicit locations and refuses unproven destinations.
- [x] Verify public delivery and the website.
- [ ] Verify the workstation Global MSI and both binaries.

## Status
ND-300 4.1.4 and the website are live. The published 3.4.0 Corporate updater now upgrades the registered pair in both default and managed custom folders. The legacy updater still checks the separate executable when launched from another copy. Windows canceled the workstation elevation request before the Global MSI started. The installed pair still reports 4.1.2. An attended Global MSI install and both hash checks remain open.

## Activity
- 2026-12-03 — Captured the [published Windows scenarios](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47240434083) and prepared a same-edition destination check. (agent: codex)
- 2026-12-03 — The [native candidate probe](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47241116528) verified implicit default and custom upgrades, an explicit destination, and refusal of conflicting ownership. The packaged installer also has a permanent 3.4.0 open-image regression case. (agent: codex)
- 2026-12-03 — [Secure Repair logs](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47242044162) recorded missing source error 1316 under the updater's temporary filename. The identical public MSI repaired successfully with the recorded name. Both channels now stage their canonical asset names and the repair matrix removes the temporary source before repair. (agent: codex)
- 2026-12-03 — [PR #63](https://github.com/QubeTX/qube-network-diagnostics/pull/63) passed the [Windows origin matrix](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47243026882) on merge candidate `219e04fdd890ccce983602f4e4c7767c9e1fe704`. Both open 3.4.0 images survived, both registered commands became 4.1.4, and no default pair appeared. The fresh, major upgrade, repair from a replacement source and absent-repair cases passed for both MSI editions. (agent: codex)
- 2026-12-03 — Release SHA `2482f7d670d736d91ac90a26850f207187e6896b` passed [main CI](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47245330051), [Apple qualification](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47245329993), [crate publication](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47246714068) and the [release workflow](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47247883590). Verified all 32 published assets and attestations, sidecars and combined checksums, plus both commands installed from crates.io. (agent: codex)
- 2026-12-03 — The [public 3.4.0 updater tests](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/47248989251) passed for default, custom and separate-copy launches. The untouched separate copy reported the historical warning while both registered binaries reported 4.1.4. [Homepage PR #35](https://github.com/QubeTX/qube-machine-report-homepage/pull/35) deployed at `984fd1077718f58d4f6f622f7fdb098a99508ade`. Verified the live download module, install guidance and source revision. (agent: codex)
- 2026-12-03 — The release Global MSI digest and attestation verified. Windows returned a canceled elevation request before starting msiexec. Both commands still resolved to the registered Program Files installation at 4.1.2. (agent: codex)
