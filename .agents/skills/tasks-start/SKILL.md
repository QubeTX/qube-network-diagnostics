---
name: tasks-start
description: >
  Set up, open, repair, upgrade, or resume a shaughv-tasks board in a project folder.
  Use for "set up my task board", "use Tasks across projects", "open my task board", "show me the board", "open my board", "stop opening the board automatically", "open the board when work starts", "change my default board view", or tasks-start.
  Creates the local dashboard and shared workplace memory, preserves existing work,
  and resumes from the current task notes. Use tasks-create to add work and
  tasks-update to triage or sync an existing board.
---

# Start or resume a task board

Write task titles, descriptions, comments, results, check-ins and checkouts in plain English.
Explain what someone noticed, what changed and how you know. Put useful technical details
in `agent evidence ID --by NAME --text DETAILS`, hidden from board views. Never include secrets.

Give the user a working board and a clear place to resume. Codex is the primary local
workflow. The same task files can support ChatGPT when its available tools can access
them; ordinary uploaded files are snapshots, not a live board connection.

## Open once or change automatic opening

Keep tasks, check-ins, repairs, upgrades and ordinary resumes in the background. The browser
opens only on an explicit request or a previously enabled startup preference.

In a trusted local project with an existing board, run the requested command directly from
the checkout and stop. Skip setup, network checks, hook offers and loading task history.

- **Open now** — `node .tasks/board-server.mjs ensure --open` starts or reuses the verified server and asks the system to open it once. Return the URL without opening it again. For a link or a host browser panel, use `ensure` alone. A one-time open leaves startup unchanged.
- **Open when work starts in this repo** — `node .tasks/board-server.mjs agent auto-open on`. Use `off` to stop or omit the value to inspect. Confirm the returned `autoOpen` value. Default off, including upgrades. The setting persists on this device across linked worktrees. It never changes another project or opens a tab on its own.
- **See who is working** — `node .tasks/board-server.mjs agent checkins [ID]` returns the latest local updates. Use `agent brief [ID]` for task context.

If the project lacks the requested command, set up or upgrade below and retry. When setup
already returned a verified URL, open that URL once for an explicit open request.

## Check access before setup

Read [host setup](references/hosts.md) for the current host. With local file and shell
access, follow the lifecycle below. Without that access, use the
[ChatGPT handoff workflow](../tasks-management/references/chatgpt.md): work from the
provided files and return proposed updates. Do not claim to launch or change a local board.

Resolve resources relative to this loaded skill. Keep all board-owned data and runtime
files under `.tasks/`. `.tasks/CLAUDE.md` is the shared workplace-memory filename retained
for compatibility; it belongs to the task system, not to one model or host.

## Change the default view

For a default-screen request, run `node .tasks/board-server.mjs agent home` in the project to read the setting. Append `overview`, `tasks` or `agents` to change it. Confirm the returned view and stop. This is local to the shared board. Ordinary tab navigation leaves the preference alone.

## User-wide setup

When installing for all projects, enable [on-demand tracking](references/updates.md#user-wide-tracking)
once with `node "<loaded-skill-dir>/assets/user.mjs" codex` or `claude` for that host.
Reuse a user installation. Never sweep other projects. If only setting up the account,
stop after confirming the rule. Otherwise continue in the requested project.

## 1. Find the board and resume

Check `.tasks/` in the current directory, then ancestors up to the project boundary.
If only an ancestor board exists, resolve whether the user wants that board or a separate
nested board. Use an existing explicit choice; otherwise ask before creating a second board.

After setup, use `node .tasks/board-server.mjs agent brief` or `brief ID` for known work.
Read full notes, milestones or memory only when the next decision requires more context.
In a linked Git worktree, run setup in this checkout. The returned `board` belongs to
`sharedFrom`, the primary checkout. Report any `preservedSnapshot` and keep its files intact.
Use the client here for edits so all workers share the board and retain their own branch.

Honor recorded tracking, title, and host choices. For boards without config, infer tracked
versus ignored from the repo's ignore rules; use `none` outside Git. Backfill additively.
Reconcile a missing root ignore entry when config already says the board is local.

## 2. Set up, upgrade, and launch

Run `node "<loaded-skill-dir>/assets/setup.mjs" --project "<project>"`. It provisions the
bundled display assets, repairs or upgrades the dashboard, and returns a verified URL.
Open that URL only if requested. Use `--repair` to keep a stopped board stopped. New Git boards
are shareable by default. Honor a personal-board request with `--local` on first setup.
Existing tracking, meaningful titles, custom columns, and Markdown records take precedence.

For the README's setup message, follow the selected scope in the agent quickstart.
Use only the project open in that chat. When the human requests hooks, run the helper with
`--hooks codex` or `--hooks claude` for the current tool. Verify the returned project, board
URL and hook status. Complete a
`needs-merge` result using the indicated project settings. Surface pending native review.
Other tools can use the board directly. [Host setup](references/hosts.md)

Each setup or upgrade checks GitHub for a stable release and applies a verified update
locally. No login is required. Use `--offline` to skip the check. If `update.skills` is
present, use that directory for the remaining steps. On `installed`, read its updated
`tasks-start/SKILL.md` once and continue at step 3. On `unavailable`, report the reason
briefly and keep working. Do not stage, commit or push during setup. See
[update and recovery instructions](references/updates.md) for older installs and host refreshes.

The helper connects both root instruction files to the same memory and guide. For incomplete
installs or missing Node consult [setup recovery](references/setup.md).

## 3. Work alongside the human

Use the [agent interface](references/agents.md) to claim work, change columns, post comments
and results, and edit Markdown against its current revision. Track a quick change on one
task. Once verified, use `finish ID --by NAME --text RESULT`. Use Review for decisions.
Keep check-ins and checkouts local. Comment on discoveries, setbacks, fixes and the next step.
Results cover the problem, investigation, solution, actual changes and evidence for closing.
For requested commits include related tracked records from `agent handoff [ID]`, even for partial work.
When continuing pushed work elsewhere, fast-forward the clean upstream branch before edits and read
`agent brief [ID]`. Find previous completions with `agent archive [ID]`. [Git handoff](references/agents.md#git-handoff)
Host events supply presence when available. Skip scheduled check-ins.

Git status is automatic. The server uses existing GitHub CLI access for a matching origin.
Check the branch menu without asking for new credentials or configuration. Give new collaborators the
[one-link guide](https://github.com/RealEmmettS/shaughv-tasks/blob/main/AGENT-QUICKSTART.md).

## 4. Orient the user

Lead a resume with where the work stands, what remains unverified, and the next useful
action. For a new board, show the verified URL and explain the everyday controls:
Overview opens immediately. Tasks holds the board and list, Agents holds check-ins, and
Memory holds shared notes. The starting view is optional and can be changed in project options.
The task panel's Copy handoff action gives the user a snapshot to paste into another chat.

Only when the working-memory marker is pending, offer to fill the gaps from the user's
real work. Read [memory bootstrap](references/memory-bootstrap.md) if they want that step.
An optional scan of connected sources needs the user's scope; unavailable connectors
do not prevent setup. Do not invent people, tasks, or context to make an empty board look full.

## Finish

For a setup request, report the project title, verified board link, tracking choice, and what was set up or
repaired. Mention missing display assets or pending native hook review when applicable.
Keep implementation details out of the ordinary orientation. For further work, route to
tasks-create (capture), tasks-update (triage/sync), or tasks-remove (retire the board).
