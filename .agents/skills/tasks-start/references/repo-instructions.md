# Connect the task system to repo instructions

On every setup or relaunch, check the target repo's **root `CLAUDE.md` and `AGENTS.md`**. These
files (or effective `AGENTS.override.md` for Codex) are what future agents read before they discover `.tasks/`, so they need a concise
top-level description of how this repo uses the task system.

- Read the effective Codex instructions and Claude root instructions if they exist. If one is missing, treat it as needing the section.
- If either file is missing a clear "Task management system" / "Tasks" section, offer to add
  one; if the operator asked for unattended setup, add it directly. Never clobber existing
  instructions — append or update only the task-system section.

Keep the pointer short. The helper provides the generated wording and preserves custom
instructions. A minimal equivalent is:

```markdown
## Task management system

Keep tracking in the background. Only on request, run `node .tasks/board-server.mjs ensure --open`
to open once or `node .tasks/board-server.mjs agent auto-open on|off` to change startup (default off).
Use `node .tasks/board-server.mjs agent brief` (or `brief ID`) for shared tasks across
worktrees. Track edits on a task. After verifying, use `finish ID --by NAME --text RESULT`.
Use plain English for task details, comments, results and local check-ins and checkouts.
Use `evidence` for technical specifics. Comment on findings, setbacks and fixes. Finish with
the problem, investigation, solution, changes and checks. Use Review for decisions.
Before a requested commit, use `handoff [ID]` and include related tracked tasks and archives.
Keep unfinished work open with a next step. Leave local activity out. See `agent help`.
https://github.com/RealEmmettS/shaughv-tasks/blob/main/AGENT-QUICKSTART.md
```
