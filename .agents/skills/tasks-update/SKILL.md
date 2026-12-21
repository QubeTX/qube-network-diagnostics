---
name: tasks-update
description: >
  Review, triage, and sync an existing shaughv-tasks board. Use for "triage my tasks", "sync my tasks", "what changed on my board", or tasks-update. Repairs the board bundle, flags overdue or unsupported completion, and fills relevant memory gaps. Use --comprehensive only for a requested wider scan of connected activity sources.
argument-hint: "[--comprehensive]"
---

# /tasks-update

Write task titles, descriptions, comments, results, check-ins and checkouts in plain English.
Explain what someone noticed, what changed and how you know. Put useful technical details
in `agent evidence ID --by NAME --text DETAILS`, hidden from board views. Never include secrets.

Keep `.tasks/TASKS.md` and `.tasks/memory/` current. Two modes:

- **Default** — sync tasks from connected tools, triage stale items, check memory for gaps.
- **`--comprehensive`** — also deep-scan chat / email / calendar / docs for missed todos and
  suggested new memories.

If `.tasks/` doesn't exist, suggest `/tasks-start` first.

## Default mode

### 1. Load current state

For a quick status request use `node .tasks/board-server.mjs agent brief [ID]` and stop.
For requested sync, use the board returned by setup. Linked worktrees share the primary
checkout’s files. Load only the records, milestones and memory needed for this sync.
Without writable project access, follow [ChatGPT handoffs](../tasks-management/references/chatgpt.md)
and return a proposed update rather than claiming files changed.

Before syncing, run `node "<tasks-start>/assets/setup.mjs" --project "<project>" --repair`.
It verifies the bundle and leaves stopped boards stopped. Review pending handoffs, comments,
results, and success criteria. Use the [agent interface](../tasks-start/references/agents.md)
for revision-checked changes.

If the installed plugin appears stale, first try the harness-native plugin update. If it is
unavailable, fails, or freshness is still uncertain, use the GitHub skill/connector to read
the current `main` guidance from `RealEmmettS/shaughv-tasks`, beginning with
`skills/tasks-update/SKILL.md` and `skills/tasks-start/SKILL.md`.

### 2. Sync tasks from external sources

Check for a connected task source:

- **Project tracker** — Asana, Linear, Jira/Atlassian, monday.com, ClickUp (whichever MCP is
  connected).
- **GitHub Issues** (if in a repo): `gh issue list --assignee=@me`, or the GitHub MCP.

Fetch tasks assigned to the user (open / in-progress) and compare against `.tasks/TASKS.md`:

| External task | In TASKS.md? | Action |
|---------------|--------------|--------|
| Found, not present | no | offer to add |
| Found, present | match by fuzzy title | skip |
| In TASKS.md, not external | no | flag as possibly stale |
| Completed externally | still Active | record external status, then run board acceptance gates |

Present the diff; let the user decide. If no source is connected, skip to step 3.

**External completion is evidence, not the acceptance oracle.** Before flipping a task done,
run `tasks-management`'s completion gates: subtasks checked; required Verification passed; and,
for consequential work, Evidence receipts current. `[~]` requires an authorized contract change;
missing or unavailable evidence remains `[ ]`. Never auto-complete or agent-waive a task because
the tracker says done.

### 3. Triage stale items

Review Active tasks and milestones and flag, leading with the most urgent:

- Two structurally equivalent attempts with no information gain, even if worded differently.
- A contradictory observation that did not invalidate dependent Status or claims.
- Repeated symptom patches under the same untested causal premise.
- Asserted completion without a matching authoritative receipt.
- A reliability claim supported by only one run.
- Open-ended work with no finite search/validation budget, checkpoint, or stop rule.
- **Overdue** (due date in the past) and **due today**.
- **At-risk milestones** — past their `(target …)` date with open children. Report each
  with progress: `Phoenix GA: 3/7 done, target 2026-08-01 (overdue) — at risk`.
- Tasks in Active 30+ days with no movement.
- Tasks with no context (no person, no project).

For each: verify/leave open? classify token, epistemic, action-policy, or false-premise
recurrence? retire or change the route? instrument? reschedule? move to Backlog? break down (hand
to `iterative-plan` if installed, otherwise split into a small, concretely demoable next action)?
Surface semantic stagnation immediately; do not wait for the 30-day age threshold.

**Keep completed work intact.** The board files each completion under `.tasks/archive/`.
Leave the checked rows and detail files in place for dependencies and milestone progress.
A new page hides committed completions, or saved ones on a private board. Use `agent archive [ID]`
to look up earlier work. Keep comment and result history when updating open work.

### 4. Decode tasks for memory gaps

For each task, decode every entity (people, projects, acronyms, tools, links) against
memory. Track what's fully decoded vs. what has gaps:

```
Task: "Send PSR to Todd re: Phoenix blockers"
- PSR → ✓ Pipeline Status Report
- Todd → ✓ Todd Martinez
- Phoenix → ? not in memory
```

### 5. Fill gaps

Present unknown terms grouped, with the task they came from, and ask. Write answers into the
right memory file (`memory/people/`, `memory/projects/`, `memory/glossary.md`).

### 6. Capture enrichment

Tasks often carry richer context than memory has — extract and update: links → project/people
files; status changes ("launch done") → update project status and demote from the hot cache;
relationships → cross-reference people; deadlines → project files.

### 7. Report

```
Update complete:
- Tasks: +3 from tracker, 1 externally completed / acceptance verified, 2 triaged
- Acceptance: 1 board-complete; 1 external-complete but still not verified
- Milestones: Phoenix GA advanced 2/7 → 3/7; 1 at risk (target passed)
- Memory: 2 gaps filled, 1 project enriched
- All tasks decoded ✓
```

## Comprehensive mode (`--comprehensive`)

Everything above, plus a deep scan.

### Scan activity sources

Gather from connected tools: **chat** (recent messages / active channels), **email** (sent
messages), **docs** (recently touched), **calendar** (recent + upcoming).

### Flag missed todos

Compare activity against `.tasks/TASKS.md` and surface untracked action items:

```
## Possible missing tasks
1. From chat (Jun 18): "I'll send the updated mockups by Friday" → add?
2. From "Phoenix Standup" (Jun 17): recurring meeting, no active Phoenix tasks → anything?
3. From email (Jun 16): "I'll review the API spec this week" → add?
```

### Suggest new memories

Surface new entities not in memory, grouped by confidence:

```
## New people (not in memory)
| Name | Frequency | Context |
|------|-----------|---------|
| Maya Rodriguez | 12 mentions | design, UI reviews |

## Suggested cleanup
- Horizon project — no mentions in 30 days. Mark completed?
```

High-confidence items offered to add directly; low-confidence asked about.

## Notes

- **Never** auto-add tasks or memories without confirmation.
- Preserve external source links when available.
- Fuzzy-match task titles to handle minor wording differences.
- Safe to run often — it only changes things when there's new info.
- `--comprehensive` always runs interactively.
- **Tracked boards: offer to commit.** If `.tasks/config.json` says `"git": "tracked"` and
  the sync changed `TASKS.md`, `MILESTONES.md`, or any detail file, offer to commit the
  board update — defer to the `git-workflow` skill if it's installed, otherwise suggest a
  normal commit. Never auto-commit.
