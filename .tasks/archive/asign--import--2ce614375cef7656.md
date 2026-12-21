# Task #asign

Imported from Completed

- [x] **Secure automatic Apple signing** - environment-only credentials, protected refs, both native signing/lifecycles verified, critical finding fixed (owner codex) (done 2026-10-06) #asign
  - [x] Merge source-bound signing and release regression coverage
  - [x] Migrate credentials and verify GitHub enforcement
  - [x] Pass native signed qualification without repository secrets
  - [x] Remove migration tooling and close the validated security finding

TT;DR: Completed. Apple credentials are restricted to protected main/release refs without an approval prompt; PRs build unsigned. Environment-only native signing and lifecycle qualification passed at the final code revision, temporary migration files were removed, and the critical Codex Security finding is fixed.

## Why
Operator authorized the implementation plan on 2026-10-06 for Codex Security finding `commit:4555afb7100881918b4c65a5fd9862ff`, PR workflow exposes Apple signing credentials. The original generated patch predates the direct PKG and 32-asset pipeline. Current main `b480a4e7b41d2f490622b56a9362e4f44f320b1d` still signs same-repository PR code.

## Scope
Change workflow authorization, GitHub ref/environment protection, seven existing Apple secret locations, regression tests, and release guidance. Preserve the two-push release process, no recurring approvals, paired binaries, native lifecycle checks, direct PKG, compatibility DMG, checksums, attestations, and immutable 32-asset publication. Do not rotate credentials, alter CLI behavior, touch unrelated PR #38, create a release, or modify existing release assets. Production publication proof is explicitly assigned to #asrel for the next normal release, as accepted in the operator plan.

## Plan
Validate source-bound workflow changes and the temporary public-key-only secret migration. Merge only after required CI and a separate bypass/regression review. Migrate existing secret values directly from a trusted runner to GitHub environment encryption, verify environment metadata and signed qualification, delete repository copies, repeat qualification, remove temporary migration artifacts/workflow, and close the finding with exact evidence.

## Impact
PRs retain native builds without Apple credentials. Every protected main push automatically tests both signed archive paths and the universal installer on Intel/ARM. Release tags wait up to 60 minutes for exact-source qualification. Incorrect environment or dependency wiring can block releases, so archive and installer consumers must be qualified together. Old immutable workflow revisions cannot use environment-only credentials; repairs use hardened tags.

## Acceptance
Functional bar: production credentials cannot reach PR/branch runs; main qualification and future tag publication remain automatic. Evidence bar: local policy/lint checks, exact-head hosted CI, live environment-denial evidence, both native archive and PKG/DMG lifecycles after repository-secret removal, and verified source/settings readback. Gate owner: operator-approved plan and repository release policy. Missing required evidence leaves the finding open. Investigate failures with concrete logs; after two equivalent attempts without information gain, change the experiment and record the blocker.

## Evidence
| Criterion | Oracle | Result | Limitation | Status |
|---|---|---|---|---|
| Local policy and syntax | Python unittest, actionlint, ShellCheck, diff check | 15 tests pass; workflow and shell lint pass | None for this gate | PASS |
| Exact-head PR validation | CI 37554619098, unsigned Mac 37554619143, Windows origin 37554619072 attempt 2, parity 37554619083, release plan 37554619343 | All successful at 37da38d5afdcc59e2ec485ed5990d11ed246992e | Windows retry recovered an unauthenticated API rate limit; no bypass | PASS |
| Environment ref policy | GitHub environment API and dummy-only run 37555792637 | Branch rejected by protection rules; job 112581596924 had runner_id 0 and no steps | No real credential was referenced | PASS |
| Source gate denial | Branch dispatch 37554295264 | Source rejected and all signing jobs skipped | Other adversarial contexts have local regression coverage | PASS |
| Protected refs | Rulesets 24618672/24618673/24618674/24618675 and PR #39 | Administrator PR merge succeeded after exact-head CI; main force/delete and release tag rewrite/delete forbidden | No additional reviewer or deployment wait configured | PASS |
| Credential migration | Run 37556321121 at 4e07898ffddd923a071c927c4c32ad4c1568baab | Seven environment names verified after pinned-public-key ciphertext import; repository Apple inventory is empty | Existing values retained without rotation or plaintext local transfer | PASS |
| First environment-backed qualification | Run 37556320620 attempt 2 at 4e07898ffddd923a071c927c4c32ad4c1568baab | Both preflights, native builds, signed/notarized archives, universal PKG/DMG, and both complete native lifecycles passed | Repository copies still existed during this first proof; attempt 3 separately proves no fallback | PASS |
| Qualification without repository fallback | Run 37556320620 attempt 3 at 4e07898ffddd923a071c927c4c32ad4c1568baab | All nine required signing/build/lifecycle jobs succeeded after repository copies were deleted; native logs show Gatekeeper acceptance and PKG/DMG equality | Does not publish or attest public assets | PASS |
| Temporary migration cleanup | PR #40 merged at 0db6d767b42ef10fd4300e21ee57cdf6e489eaae; migration artifact 11454597567 | Migration/probe workflow sources absent from protected main; ciphertext artifact count is zero; local ciphertext/importer and temporary probe branch removed | Prior immutable commits and redacted run logs remain as audit evidence | PASS |
| Final code revision | Main CI 37558357057 and automatic native signing 37558357108 at 0db6d767b42ef10fd4300e21ee57cdf6e489eaae | All CI and all nine required native signing/build/lifecycle jobs passed; actual lifecycle logs 112592199914/112592200510 confirm both containers accepted and byte equality | Publication and legacy bridge proof remain #asrel, not claimed here | PASS |
| Finding closure | Codex Security commit:4555afb7100881918b4c65a5fd9862ff | Closed fixed on 2026-10-07 01:53:28 UTC, version 20, with exact commit/run/settings evidence | No claim that existing releases were republished | PASS |
| Scope preservation | GitHub latest release and original checkout/PR #38 readback | v4.0.1 still has 32 assets at d76af2b2e282440e2e28c31c8b05d5d8833f458f; original checkout and PR #38 remain at a4668eb597e0fb9eb9fd6194def7346c60c79aa5 | A rustls/webpki lockfile patch was necessary to pass the inherited security audit | PASS |
| Downgrade contract | Native CI jobs 112583271793/112583271845 and lifecycle jobs 112586016859/112586016874 | Updater older-version comparisons pass; explicit PKG downgrade, repair and reinstall pass | Preserve existing behavior: the automatic updater declines older versions, but a deliberately launched PKG may downgrade. The accepted plan's phrase "downgrade refusal" applies to the updater, not manual installation | PASS |

## Verification
- [x] Exact-head CI, actionlint, ShellCheck and security policy regressions pass
- [x] Live GitHub environment/ref denial checks pass and all seven Apple secrets exist only in apple-signing
- [x] Exact-main qualification signs both archives and passes universal PKG/DMG lifecycles on Intel and Apple Silicon after repository-secret removal
- [x] Migration workflow/ciphertext removed and Codex Security finding closed with exact evidence

## Status
Done on 2026-10-06. Both attempts 2 and 3 of run 37556320620 passed at 4e07898, with attempt 3 proving environment-only signing after repository-copy deletion. Cleanup PR #40 passed CI 37557868310, unsigned Mac 37557868339, parity 37557868506 and release plan 37557868713 at d31f5c6f8f01aa7f34c6b67b0286184d15ba949d, then merged at 0db6d767b42ef10fd4300e21ee57cdf6e489eaae. Its automatic signing run 37558357108 and main CI 37558357057 also passed, and the critical finding is fixed. Review traced all entry points, source/artifact identity, both credential consumers, immutable releases, and candidate-only replacement on complete retries. Original checkout and PR #38 remain untouched. Applicable repository policy allows only Opus/Sonnet subagents, unavailable through this harness; the fix-finding skill's separate review-pass fallback was used instead of substituting a model. The sole release-publication follow-up is explicitly scoped in #asrel and does not authorize an early release.

## Activity
- 2026-10-06 — final cleanup SHA 0db6d767b42ef10fd4300e21ee57cdf6e489eaae passed main CI and all nine native qualification jobs. Read actual Gatekeeper/lifecycle logs, reconfirmed zero repository Apple secrets/seven environment secrets/zero ciphertext artifacts, and closed the critical finding as fixed (version 20). All #asign verification gates are complete; next normal publication proof remains #asrel (agent: codex)
- 2026-10-06 — environment-only qualification attempt 3 passed; actual native logs accepted both containers and verified the complete lifecycle. Removed ciphertext artifact/local files and merged cleanup PR #40 after all exact-head checks passed. Protected main no longer contains either temporary workflow; final code revision is automatically qualifying (agent: codex)
- 2026-10-06 — verified native lifecycle logs show Gatekeeper acceptance and PKG/DMG byte identity; reconciled the plan's downgrade wording with the existing explicit-manual-downgrade contract and native updater comparison tests. Bounded each qualification API request by the remaining 60-minute deadline; all 15 local regressions pass (agent: codex)
- 2026-10-06 — first full environment-backed native qualification passed at 4e07898 (run 37556320620 attempt 2). Deleted all seven repository secret copies, verified empty repository/seven environment inventories, cleared only this run's five ephemeral candidate artifacts to preserve stable names on retry, and started full attempt 3. No published release asset was changed (agent: codex)
- 2026-10-06 — merged PR #39 after every relevant exact-head run passed; proved GitHub environment denial with a dummy-only branch job, imported seven existing values using ciphertext-only migration, and restarted main qualification after import. Prepared temporary-workflow cleanup and stable-name candidate-artifact replacement for full retries; public release assets remain immutable (agent: codex)
- 2026-10-06 — PR #39 at f64e11a passed policy/lint/dist/parity but required audit found newly published RUSTSEC-2026-0285 in inherited rustls 0.23.36. Narrowly updated rustls to patched 0.23.45 and required webpki 0.103.15; local cargo audit and locked metadata pass. Live branch dispatch 37554295264 was rejected before every signer, as expected (agent: codex)
- 2026-10-06 — created from the operator-approved implementation plan; confirmed current main and 32-asset contract (agent: codex)
- 2026-10-06 — added source-bound signing jobs, exact-SHA qualification wait, signed archive qualification, policy regressions, environment and ref restrictions; first 14 policy tests and lint checks pass (agent: codex)
- 2026-10-06 — separate bypass/regression pass added the qualification gate to manual repairs; 14 policy tests, actionlint and ShellCheck pass again. Added a temporary no-real-secret branch probe for independent GitHub environment enforcement, and dummy sealed-box round-trip before migration reads credentials (agent: codex)
