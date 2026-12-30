# Tasks

## Backlog
- [ ] **Qualify SpeedQX v5 on physical iOS and Android** - exact uploaded build, accessibility, lifecycle and animation performance #sqphys
- [ ] **Qualify SpeedQX v5 repeatability on lossy and provider paths** - preserve missed targets and predeclare controlled comparisons #sqacc
- [ ] **Bound SpeedQX provider metadata and constrain discovered endpoints** - independent Medium/Low review follow-ups and inherited dependency advisories #sqsec
- [ ] **Share one immutable topology snapshot across diagnostics** - preserve serialized shapes while eliminating cross-module timing disagreement (ms #p36) #top
- [ ] **Expand hosted Unix updater fault injection** - add crash, filesystem, and rollback transition coverage (ms #p36) #ufi
- [ ] **Qualify the macOS service cycle on disposable hardware** - keep the production gate off until the destructive matrix passes (ms #p36) #msc
- [ ] **Repeat read-only real-Mac diagnostic smokes** - validate final parsers and both public architectures on safe hardware (ms #p36) #mrd
- [ ] **Design safe post-finalize cross-edition Windows unregistration** - remove retained installer registrations without nesting MSI transactions (ms #p36) #arp

## To-Do

## Active
- [ ] **Add the ND-300 startup menu and ship both terminal menus** (owner Codex) #72bc61

- [ ] **Preserve the registered Corporate MSI upgrade folder** - reproduce the 3.4.0 report and verify older updaters, release and workstation (owner codex) #msifolder

- [ ] **Fix MSI error 2753** - verify both installer editions and deploy the patch to the workstation (owner codex) #msi2753

- [ ] **Compare live SpeedQX with Ookla and assess measurement accuracy** - alternating browser trials, inspect both measurement contracts, retain limits and correct demonstrated flaws (owner codex) #sqcmp
  - [ ] Record predeclared alternating live comparisons on the same connection
  - [x] Evaluate primary-source methods and SpeedQX implementation against an explicit measurement target
  - [x] Record evidence and justified conclusions without claiming unproven comparative accuracy

## Done
- [x] **Choose Quick or Deep and manage M-Lab permission when opening SpeedQX** (owner Codex) #9138e3
- [x] **Identify the network tool at each end of a terminal update** (owner Codex) #f73536
- [x] **Publish the ND-300 release with SpeedQX 6.2 and verify the installers and download page** (owner Codex) #3c9d96
- [x] **Compare ND-300 speed measurements with SpeedQX 6.2 and bring validated improvements to both native commands** (owner Codex) #414cb4
- [x] **Keep task tracking in the background until the board is requested** (owner Codex) #bcf10c
- [x] **Speed up Windows and Linux technician checks** - shipped 4.2.2 and verified the Global MSI upgrade (owner codex) (done 2026-12-13) #perf421
  - [x] Compare technician timing and report coverage on Windows
  - [x] Verify Linux socket collection and cross-platform release checks
  - [x] Publish the crate, installers and homepage and verify both commands after upgrading the Global MSI.
- [x] **Release native Mac Wi-Fi diagnostics** - verify physical readings, compare cost and ship all platforms (owner codex) (done 2026-12-11) #mac420
  - [x] Verify native Wi-Fi and partial protocol reporting on Apple Silicon
  - [x] Record paired performance, feature, and speed-test results
  - [x] Qualify the exact release commit and verify public artifacts and homepage
- [x] **Fix macOS startup without Homebrew XZ** - 4.1.5 Mac archives and native launches verified, all 32 assets published, and installation guide deployed (owner codex) (done 2026-12-05) #macxz
- [x] **Ship technician shortcut and reading-guide fixes** - make available actions visible, package the Unix guide, and verify the public release and workstation upgrade (owner codex) (done 2026-12-03) #key412
- [x] **Fix Windows MSI self-updates from paths with spaces** - publish verified MSI property quoting; direct recovery documented for affected clients (owner codex) (done 2026-12-02) #msiarg
- [x] **Make network readings scannable** - measured ping, grouped technician findings and optional interpretation guides (owner codex) (done 2026-12-01) #scanui
- [x] **Live ND-300 technician reports and reliable readings** - responsive reports, partial evidence, configuration and paired installer verification (owner codex) (done 2026-12-01) #liveui
  - [x] Preserve and qualify live readings and partial results
  - [x] Verify keyboard navigation, terminal sizing and saved settings
  - [x] Qualify installer timings and paired verification
- [x] **Skip expensive checks for documentation-only changes** - full implementation qualification and docs-only PR/main skips verified; exact-source publication boundaries preserved (owner codex) (done 2026-11-11) #docci
  - [x] Implement and test classification, required checks and release evidence boundaries
  - [x] Pass independent review and full implementation CI, then merge
  - [x] Verify documentation-only PR/main execution and record completion evidence
- [x] **Remove redundant release compilation** - verified Windows archive reuse and pinned audit caching merged; hosted packaging and fresh-advisory cache proof passed (owner codex) (done 2026-11-11) #cieff
  - [x] Verify the same-source Windows archive acquisition and all installer outputs without publishing
  - [x] Prove cached audit tooling still runs a fresh advisory check
  - [x] Pass review and hosted CI, merge, and record measured limits
- [x] **Reconcile security PRs 42–46 and release the needed fixes** - current-source relevance, regression coverage, protected release and public verification (owner codex) (done 2026-11-11) #sec42
  - [x] Investigate each PR against current main and reconcile relevant fixes
  - [x] Pass security and cross-platform reviews plus required validation
  - [x] Complete the existing 4.0.2 release and homepage update after reusable preflight
  - [x] Verify public artifacts and record exact release evidence
- [x] **Verify the first environment-backed Apple release** - 4.0.2 complete32assets/source attestations and both native bridges; separate exact-tag repair evidence (needs #asign) (owner codex) (done 2026-11-11) #asrel
- [x] **Secure automatic Apple signing** - environment-only credentials, protected refs, both native signing/lifecycles verified, critical finding fixed (owner codex) (done 2026-10-06) #asign
  - [x] Merge source-bound signing and release regression coverage
  - [x] Migrate credentials and verify GitHub enforcement
  - [x] Pass native signed qualification without repository secrets
  - [x] Remove migration tooling and close the validated security finding
- [x] **Remove automatic Claude Code PR review** - automatic workflow removed; all 9 remaining workflows pass actionlint (owner codex) (done 2026-09-05) #crh
- [x] **Implement SpeedQX v5 measurement and instrument** - ND300 4.0.1 and all 32 assets verified, website/homepage live, iOS 3.0.0 (16) uploaded; physical qualification and lossy-path targets remain disclosed follow-ups #sq5
  - [x] Versioned traces and deterministic regression coverage
  - [x] Bounded provider acquisition and cross-surface integration
  - [x] Cassette redesign and responsive visual checks
  - [x] Documentation and exact revision validation evidence
  - [x] Owner release authorization with dated physical/accuracy deferrals
  - [x] Independent security review and production release
- [x] **Commit portable cross-agent project tooling** - PR #31 merged portable Claude/Codex safeguards and ignored generated installer output (ms #p36) #agt
- [x] **Ship the direct native macOS PKG channel** - v3.7.3 published the versionless direct PKG, preserved legacy DMG updates, passed hosted/public/Alienware gates, deployed the homepage, and closed exact evidence (ms #p36) #pkg
- [x] **Clean merged branches and worktrees in both repositories** - audited and pruned refs/worktrees, preserved user files, enabled automatic deletion, and left only main (ms #v36) #cln
- [x] **Close release documentation with exact evidence** - PR #23 passed exact-head/main CI, merged, and skipped the already-published crate idempotently (ms #v36) #doc
- [x] **Repair public updates and upgrade the Alienware** - v3.6.4 passed public matrices and upgraded this Global MSI host from 3.5.2 with exact public bytes (ms #v36) #wup
- [x] **Merge and verify the ND-300 homepage update** - PR #8 deployed the 3.6.4 fallback through Vercel and obsolete PR #7 closed (ms #v36) #web
- [x] **Publish and verify ND-300 v3.6.2** - exact tag `f3d83fc`, run `29609073182`, 28 assets, Apple trust, checksums, and attestations all passed (ms #v36) #rel
- [x] **Repair PR #18 release and cross-platform blockers** - exact head `4b2c623` passed every PR gate and both specialist reviews (ms #v36) #prf
- [x] **Harden Windows install ownership and uninstall lifecycle** - candidate run `29601781683` passed all five disposable origins (ms #v36) #win
- [x] **Run pre-merge validation and Alienware smoke** - local, installer, candidate VM, and non-mutating physical checks passed (ms #v36) #val
- [x] **Merge exact-SHA candidate and publish the crate** - merge `2dd0f92`, exact-main CI, and public crates.io 3.6.0 all passed (ms #v36) #mrg
