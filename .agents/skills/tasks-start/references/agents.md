# Agent operations

Run these from the selected project. The client starts or reuses its local board and verifies its identity. All agent actions work with the browser closed. Each command writes one JSON result to stdout. Errors go to stderr with a nonzero exit code.

| Action after `node .tasks/board-server.mjs agent` | Effect |
| --- | --- |
| `home` / `home overview` / `home tasks` / `home agents` | Read or change the default screen. Map “board” to Tasks and “activity” to Agents. The saved choice is returned directly. |
| `auto-open [on\|off]` | Read or change automatic opening at the start of work. Off by default. Local to this project and its linked worktrees. Use only on request. |
| `checkins [ID]` | Read the latest report from each session still checked in, optionally for one task. Check the report and last-seen times before assuming someone is online. |
| `handoff [ID]` | Brief plus the live board’s branch, upstream and changed task records. No staging or network sync. |
| `archive` / `archive --search WORDS` | Ten most recent matching snapshots by title or ID. |
| `archive ID` / `archive FILE` | Latest completion for that ID, or one exact filename from the list. Includes the introducing commit when available. |
| `brief` / `brief ID` | Up to eight open tasks or one task’s latest context, open steps and checks. |
| `checkin ID --by NAME --text UPDATE` | Update local presence only. Use comment for durable information. |
| `evidence ID --by NAME --text DETAILS` | Save technical notes for agents. Use `--file PATH` for multiple lines. |
| `checkout ID --by NAME [--text UPDATE]` | End this check-in without closing its task. |
| `finish ID --by NAME --text RESULT` | After verification, save the result and close against those revisions. If closure fails, resolve the issue and retry with `complete ID`. |
| `help` | Show the available commands and flags. |
| `read board` / `read milestones` | Return the Markdown index and its revision. |
| `read task ID` / `read milestone ID` | Return the whole Markdown record and revision, including custom sections. |
| `read memory-tree` / `read memory PATH` | List memory files or read `CLAUDE.md` or a Markdown file beneath `memory/`. |
| `create --title TITLE [--to COLUMN] [--by NAME]` | Add a task and return its generated ID. |
| `claim ID --by NAME` | Claim an unassigned open task. An existing different owner is reported. |
| `move ID --to COLUMN` | Move the task and its subtasks together. Use the column's displayed name. |
| `comment ID --by NAME --text TEXT` / `result ID --by NAME --text TEXT` | Append a timestamped entry under **Comments** or **Results**. |
| `criterion ID --text TEXT` | Add an open success criterion under **Verification**. |
| `write task ID --revision HASH --file edited.md` | Save a revised record, including criterion states, evidence, comments, and results. |
| `write board --revision HASH --file edited.md` | Edit columns, owners, tasks, subtasks, dependencies, or milestone references. |
| `complete ID` / `reopen ID` | Apply the completion checks and move the task into or out of the completion column. |
| `write board --delete ID --revision HASH --file edited.md` | Remove the named row and its associated detail in one guarded operation. |

Use one task for small changes. Skip check-ins unless another person or agent would benefit. For longer jobs, report a decision, changed approach, blocker or handoff. An ordinary comment or result updates an existing check-in. Completion ends sessions on that task.

Identity uses `--session KEY`, then `CODEX_THREAD_ID`, `CLAUDE_CODE_SESSION_ID`, author, or a checkout default. Use a stable distinct key when the host supplies none. A matching host event updates presence without a prompt. An agent comment alone never implies presence. With a linked checkout, run setup here once and always use the client here. The primary checkout stores the live records. An `overlap` response names paths changed in other worktrees. Compare the edits before proceeding. Git cannot distinguish two agents editing one checkout.

To retire a milestone, clear its task references with a board edit, remove its index row, then remove its detail with `delete milestone ID --revision HASH`.

`write` also accepts `milestones`, `milestone ID`, or `memory PATH`. Supply the revision returned for that exact document. Input can also come from stdin. The Markdown payload is the full intended document. A conflict means someone else saved first. Read again and reconcile the changes. The local live client is preferred while other operators are editing.

Task notes are Markdown sections. A short author-attributed entry belongs in `## Comments`, a human-readable outcome in `## Results`, and acceptance checks under `## Verification` as `- [ ]` or `- [x]`. Preserve all custom sections. Keep project secrets in the project's existing secret store or its ignored `.tasks/secure/` folder.

[Task formats](../../tasks-management/references/formats.md) · [Completion and evidence](../../tasks-management/references/task-records.md) · [Server API](board-server.md)

## Writing task notes

Give the human the whole story in plain English. Write descriptions, comments, results,
check-ins and checkouts for someone who may never read the code. Mention a setback and
how you got past it. A result should cover the problem, what you checked, the fix you
chose, what you changed and how you confirmed it. A sentence or two can do all five.

> Uploads started over if the connection dropped. I unplugged the network during a large
> upload and found the app lost its place. I made it save progress after each part. The
> same file now resumes where it stopped and arrives intact.

Put optional file paths, variable names, commands and test output under `## Evidence`
with `node .tasks/board-server.mjs agent evidence ID --by NAME --text DETAILS` before
finishing. It travels with the task and is omitted from the board, editor and archive view.
Keep the finding and its impact in the visible note. Never store secrets in either place.

## Git handoff

- Work locally. A Git remote is optional. When resuming pushed work from another device, verify the intended branch and configured upstream. Before edits, use `git pull --ff-only` once on a clean, idle checkout if safe and authorized. Skip dirty, busy, diverged, detached or offline checkouts. Never automatically stash, reset, rebase or switch. Say when the remote work is unavailable. Read `brief [ID]` after syncing.
- Preserve unfinished work. Use a short `comment` for progress, discoveries, setbacks, their resolution and the next step. Check-ins, checkouts, presence and home preferences are local only. Leave incomplete tasks open, including across commits. Use `finish ID --by NAME --file PATH` for a multiline result. Include the problem, what you inspected, the solution, implementation and tests or other evidence that justified completion. A small fix can fit in one sentence. Record limitations honestly.
- For a requested commit, use `handoff [ID]` before staging. On a tracked board review `git.changed`, including new files. If truncated, review remaining paths under the same record directories. Include relevant hunks of `.tasks/TASKS.md`, `.tasks/tasks/ID.md` (comments and results), affected milestones, and the new `.tasks/archive/` snapshots. Verify the staged diff. Never stage the entire folder, ignored files, sessions, secrets, unrelated work or setup churn. Keep private boards private. Push only as authorized, then confirm which branch contains the work. A commit by itself stays local.
- With `sharedFrom`, task paths refer to the primary checkout. Never stage the linked checkout’s stale copy or silently commit on another branch. Coordinate one writer for the board. If the code branch needs the same changes, transfer only reviewed record hunks to that branch after checking its baseline. Preserve both sides on conflict. Reconcile the same task by ID, retain open checks, distinct comments, results and archive snapshots. Never choose completion solely because one side marked it done.
- A tracked installation can have an uncommitted index. `records: local` means the task index is outside the Git index. Never force-add it. For a requested first repository install review the intended paths explicitly. `unknown` or `conflicts` needs inspection before staging. Starting or updating Tasks itself never authorizes a pull, commit or push.
