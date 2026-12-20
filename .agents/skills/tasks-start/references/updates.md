# Updating SHAUGHV Tasks

Use the open project only. Resolve its root in the current checkout. Keep the user's
tracking choice, hooks, task records, memory and credentials intact. Never stage, commit,
push or change branches as part of starting or updating Tasks.

## Open or update

1. Run `node "<loaded-skill-dir>/assets/setup.mjs" --project "<project>"`. If the skill
   is missing and the project already has the launcher, run `node .tasks/setup.mjs` in
   that checkout. Add `--repair` for an upgrade that should leave a stopped board stopped.
   Use `--offline` when the user wants to skip the release check.
2. Check the JSON once. Confirm `project`, `board`, `version`, `assets`, and any
   `sharedFrom`, `preservedSnapshot` or hook result. If `update.skills` is returned,
   resolve subsequent skill files and references there. Read the updated
   `tasks-start/SKILL.md` from that directory once when newly installed. Continue at
   the work step and skip a second setup.
3. Open the verified `url` on a normal start. Give the user their link and any action
   they need to take. Run `node .tasks/board-server.mjs agent brief` to resume. Load
   only the relevant record. Keep a routine update to one line.

The helper checks the public [latest stable release](https://github.com/RealEmmettS/shaughv-tasks/releases/latest)
once per explicit start. It sends no project details or credentials. The CDN supplies
display assets. GitHub supplies all seven skills. Hook events, board viewing and routine
task commands skip release checks. The optional GitHub health view uses existing local
`gh` access independently. Leave it unavailable if the user has no login.

- **installed** — The release archive passed the size, SHA-256 and version checks.
  Setup installed its skills under the shared board's ignored `.releases/` folder and
  ran the new helper with the original project and options. The tracked runtime can
  change locally. An update leaves host-managed plugin folders and other repos alone.
- **current** — Continue with the newest available local version. Never downgrade.
- **offline** — The user chose to skip the check. Use the local copy.
- **unavailable** — The release check or download failed. Continue with the working
  copy, report the short reason and retry on the next explicit start. Never execute an
  unverified download or silently claim the installation is current. Linux ZIP extraction
  uses `unzip`. macOS and Windows use the system `tar`.

## Older installs and host refresh

For a pre-updater version, or when asked to update the host's skill picker too, identify
the existing install before acting. Keep its scope. Refresh only SHAUGHV Tasks.

- **Project skills** — Run the matching Codex or Claude Code command from the
  [quickstart](https://github.com/RealEmmettS/shaughv-tasks/blob/main/AGENT-QUICKSTART.md)
  in this project. Preserve modified skill files before replacing them. Avoid a blanket
  update of unrelated skills. Omit hook flags unless the requested setup includes hooks.
- **Codex marketplace** — `codex plugin marketplace upgrade shaughv-tasks`, then
  `codex plugin add shaughv-tasks@shaughv-tasks`.
- **Claude Code marketplace** — `claude plugin marketplace update shaughv-tasks`, then
  `claude plugin update shaughv-tasks@shaughv-tasks`.
- **Manual** — Get `shaughv-tasks.zip` and `SHA256SUMS.txt` from the same stable release.
  Check the ZIP's SHA-256 against its entry before extracting. Use its
  `skills/tasks-start/assets/setup.mjs` in the selected project.

After a host refresh, run the new helper by its resolved path. A host can require a new
chat to refresh its picker. If a newer board is already installed, use its own launcher
or the matching release. Never delete the board to fix a version mismatch.
