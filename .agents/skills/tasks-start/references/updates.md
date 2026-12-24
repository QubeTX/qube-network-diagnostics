# Updating SHAUGHV Tasks

Use the open project only. Resolve its root in the current checkout. Keep the user's
tracking choice, hooks, task records, memory and credentials intact. Never stage, commit,
push or change branches as part of starting or updating Tasks.

## Open an existing board

Only when the operator asks to see the board, run `node .tasks/board-server.mjs ensure --open` and return the URL. This command opens it once without a release check. Use `agent auto-open on` or `agent auto-open off` only when asked to change the local preference for future work.

## Set up or update

1. Run `node "<loaded-skill-dir>/assets/setup.mjs" --project "<project>"`. If the skill
   is missing and the project already has the launcher, run `node .tasks/setup.mjs` in
   that checkout. Add `--repair` for an upgrade that should leave a stopped board stopped.
   Use `--offline` when the user wants to skip the release check.
2. Check the JSON once. `records` reports whether Git already tracks this board.
   `sharedFrom` identifies the primary checkout. Leave a linked checkout’s
   `preservedSnapshot` alone. Setup backfills completed records without staging anything. Confirm `project`, `board`, `version`, `assets`, and any
   `sharedFrom`, `preservedSnapshot` or hook result. If `update.skills` is returned,
   resolve subsequent skill files and references there. Read the updated
   `tasks-start/SKILL.md` from that directory once when newly installed. Continue at
   the work step and skip a second setup.
3. Open the verified `url` only on request. Give the user their link and any action
   they need to take. Run `node .tasks/board-server.mjs agent brief` to resume. Load
   only the relevant record. Keep a routine update to one line.

The helper checks the public [latest stable release](https://github.com/RealEmmettS/shaughv-tasks/releases/latest)
once per setup or upgrade. It sends no project details or credentials. The CDN supplies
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
  copy, report the short reason and retry on the next setup or upgrade. Never execute an
  unverified download or silently claim the installation is current. Linux ZIP extraction
  uses `unzip`. macOS and Windows use the system `tar`.

## User-wide tracking

When the user chooses all projects, install the plugin or all seven skills for that account. From the installed tasks-start directory run `node assets/user.mjs codex` or `node assets/user.mjs claude` for the requested host. Verify `enabled`, `version`, `instructions` and `launcher`. The helper writes a single managed block into the active user instructions and saves a local copy of the tools. It honors CODEX_HOME and CLAUDE_CONFIG_DIR. Re-running this helper after a host refresh removes the previous account SessionStart opener. It preserves unrelated hooks and project reminders. The first-work check honors the project’s local automatic opening preference, off by default. Use `--no-open` for maintenance and subagents. A marketplace download alone does not edit user instructions. For other agents with user instructions, use the same before-work policy with the installed setup helper in each trusted project.

In a fresh session, before edits or work needing task tracking, run `node "<launcher>"` from the project root once. A specific folder can be given with `--project PATH`. Skip read-only requests and honor opt-outs. Never run this across a directory of unrelated repositories. The launcher checks GitHub once, caches verified releases for the account, and uses the installed copy when offline. Use `--offline` to skip the check.

- **current** means continue immediately. Skip the setup guide, board history and repeat checks.
- **installed**, **updated** or **repaired** means continue with the prepared project. New automatic boards stay private under `.tasks/`. Existing boards retain their settings. Linked worktrees use the primary board. Project skill files replaced by the launcher are backed up under `.tasks/secure/upgrades/`. Leave unrelated files and host caches alone.
- If the result includes `project`, run task commands there. If an update is unavailable, mention that once. Surface setup errors concisely. Never overwrite a newer board, change tracking or retry in a loop.

Use `node .tasks/board-server.mjs agent brief` only when needed to find existing work. Reuse a matching task, or create one. Report meaningful changes and finish verified work. Leave the browser alone, skip polling and avoid installing project hooks during automatic setup.

To remove the standing instruction and any legacy account opener, rerun the matching `user.mjs` command with `--remove` before uninstalling the plugin. Project boards stay intact.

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
