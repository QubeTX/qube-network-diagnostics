# Mac startup without Homebrew XZ

## Verification
- [x] Inspect both 4.1.4 archives and both commands for the reported Homebrew dependency.
- [ ] Qualify the corrected archives on both native architectures.
- [ ] Verify the public release and website.

## Status
The patch builds the macOS archive decoder statically and checks packaged library paths before launch.

## Activity
- 2026-12-05 — Verified both published archive checksums and found Homebrew liblzma references in all four binaries. Added dependency checks for both Homebrew prefixes. (agent: codex)
