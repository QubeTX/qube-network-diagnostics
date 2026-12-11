TT;DR: On a future safe Mac, repeat read-only native ARM and Rosetta Intel smokes against quarantined public archives and inspect final diagnostic presentation.

## Why
The final parser pass added richer macOS connection, IPv6/process, DHCP, VPN, TLS/DNS, and networkQuality handling after earlier physical smokes. Fixtures and hosted builds cover correctness/trust, but a real Wi-Fi host offers richer presentation evidence.

## Plan
Run native ARM table/core JSON/technician JSON and Rosetta x86_64 from quarantined public archives. Inspect interface count/name, connected Wi-Fi metadata, listeners, IPv6 endpoints, DHCP normalization, VPN state, TLS evidence, and DNSSEC wording without publishing private values. Never run `fix`.

## Impact
Adds confidence in macOS 26 live output without mutating network state. It does not block release because both hosted architectures and public Gatekeeper checks remain authoritative.

## Acceptance
Output matches actual host state, both architectures terminate within caps, sensitive SSIDs remain unavailable, dormant tunnels are not classified as VPNs, and Gatekeeper reports Notarized Developer ID for both binaries.

## Verification
- [x] Native ARM public archive smoke passes
- [ ] Rosetta Intel public archive smoke passes
- [x] Live topology/presentation matches the physical host
- [x] Gatekeeper reports Notarized Developer ID for both binaries

## Status
Native ARM, live topology and Gatekeeper checks passed on the M6. The local Rosetta Intel check remains open because this Mac has no translation runtime. The release also passed on a native Intel runner.

## Activity
- 2026-07-17 10:18 — migrated ND36-010 to Backlog (agent: codex)
- 2026-12-11 — Verified public v4.2.0 at `2e87c058c9458a2183373728d132fad769eccce3`. Both binaries passed Gatekeeper on the physical M6. Native scans terminated within their caps, and comparisons against 15 OS observations passed. See [physical and release evidence](mac420.md) and the [native Intel release run](https://github.com/QubeTX/qube-network-diagnostics/actions/runs/48722802414). (agent: codex)
