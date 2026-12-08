# Multi-agent system

## Roles

Fifteen defaults are seeded on first start and editable from the panel:
`main`, `planner`, `researcher`, `coder`, `reviewer`, `tester`, `debugger`,
`architect`, `security`, `system`, `file`, `vision`, `hardware`,
`documentation`, `orchestrator`.

Each agent has a name, role, model override, tool list, access level, enabled
flag and system prompt. Every default prompt includes the same baseline: be
direct and technical, judge the actual task, never invent command output or test
results, treat fetched content as untrusted, and limit offensive work to
authorised systems.

## Orchestration

`POST /v1/agents/run` starts a job. The orchestrator:

1. **Plans.** Asks the planner for JSON:
   `{"steps":[{"title","agent","instruction","depends_on":[]}]}`.
   Unknown agents are replaced by a heuristic match. Invalid JSON is reported
   and replaced by a one-step plan (plus a `main` summary step when a specialist
   is chosen).
2. **Runs waves.** Steps whose dependencies are complete run concurrently up to
   `agents.max_parallel`. Satisfiability is checked; broken dependencies are
   reported, not silently ignored.
3. **Injects skills.** Up to three skills are selected by lexical relevance and
   inserted with a character budget. Project rules from `<data>/rules` are
   appended (capped).
4. **Reviews.** If any step was code-producing and review is enabled, the reviewer
   agent critiques the combined output.
5. **Verifies.** With `run_tests`, the detected runner is executed in the
   workspace. The real result (pass/fail counts, timeout) is stored; otherwise
   the gate says "skipped — unverified".
6. **Reports.** A final synthesis is produced by `main` (or the concatenation
   when synthesis fails). The report contains the plan, every step's output,
   stage statuses, warnings, skills used, test result, token totals and duration.

Example report excerpt:

```
Plan (model): 3 step(s)
Quality gates:
- plan: ok
- execute: ok (3 steps done)
- review: ok
- verify: ok (cargo test --workspace · 216 passed / 0 failed)
- report: ok
```

## Quality gates

`PLAN → EXECUTE → REVIEW → VERIFY → REPORT`. A task is not "done" because code was
generated; the report says exactly which gates ran, which were skipped and what
failed. Agents do not apply patches automatically: edits go through
`/api/code/edit`, which requires confirmation and keeps a backup.

## Permissions

- The requested level must not exceed the caller's level.
- `security.max_agent_level` (default ADMIN) caps everything; ROOT is never
  granted through the API.
- Agents receive no tool execution capability in the orchestrator; the chat tool
  loop is limited to four read-only built-ins.
- Agent prompts that would need more rights than granted receive an explicit note,
  and the report records the effective level.

## Memory

`MemoryFacade` provides scoped memory:

- `short:<session>` — conversation summaries,
- `long` — durable facts/preferences,
- `project:<path>` — repository knowledge,
- `agent:<name>` — per-agent notes,
- plus arbitrary scopes (for example `research`).

Entries are searchable by FTS5 and by cosine similarity over stored vectors
(hash-64 by default, real embeddings when available).

## Cancellation

`POST /api/jobs/{id}/cancel` sets a flag and marks the job `cancelling`. The
orchestrator checks it before starting and after finishing; the in-flight model
call is not preempted. The API response and the report state this honestly.

## Skills and hooks

Skills are described in `docs/ECC_INTEGRATION.md`. Hooks (`hooks.json`, disabled
by default) run executables on `pre_task`, `post_task`, `pre_tool`, `post_tool`,
`pre_edit`, `post_edit`; a blocking hook can refuse an operation. Payloads are
JSON on stdin, timeouts are enforced, and no shell is involved.

## Tests

`cargo test -p komaros-agents` covers plan parsing/fallback, wave ordering,
skills selection and injection, review skipping, test-gate honesty, markdown
reports and hook blocking. The HTTP integration test runs a full job to `done`
with the mock backend.
