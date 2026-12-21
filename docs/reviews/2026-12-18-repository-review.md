# DevFlow AI repository review

Date: 2026-12-18. Branch `dev` at `fa80f94`, clean tree. No repository files were changed.

Each finding is marked **[verified]** (reproduced with a command), **[code]** (read in source) or **[docs]** (read in documentation).

## Summary

The foundation is small and its checks pass: 15 tests, Ruff, Pyright, Compose config and the docs validator. The problems are these:

1. The docs validator's PASS cannot be trusted, because two of its checks are broken.
2. The documented local (non-Docker) workflow does not work.
3. The design documents still contradict accepted decisions, including the approval-safety rule.
4. The Milestone 2 schema has errors and gaps that should be fixed before anyone writes a migration.
5. There is still no CI.

The documentation is very large compared with the code (about 600 KB of Markdown against a few hundred lines of Python), and most of the drift comes from the same rule being written in several places.

## 1. Fix now: code and tooling

| # | Finding | Evidence | Fix |
|---|---|---|---|
| 1.1 | **The validator does not split files into lines.** In `tools/validate-docs.ps1` lines 316 and 609, `-split` is passed to `Read-TextFile` as an ignored argument, so each file is one "line". The negation window then crosses lines and hides claims. | [verified] A fixed copy of the script fails with 1 defect (`.agent-state/CURRENT.md` line 8); the original passes. | `@((Read-TextFile -Path $fullPath) -split '\r?\n')`. The source also has a literal CR inside that string; remove it. Then fix the defect it reveals. |
| 1.2 | **`.env` is not found when running from `backend/`.** `config.py` reads `.env` relative to the current directory, while the README creates it at the root and then says `Set-Location backend; uv run devflow-api`. Local `alembic` goes through the same loader. | [verified] With `.env` in the parent directory, `load_settings()` reports `DEVFLOW_DATABASE_URL: Field required`. | Resolve the root `.env` from the module path, or document `uv run --env-file ../.env ...`. |
| 1.3 | **JSON logs drop exceptions.** `JsonFormatter` ignores `exc_info`, and production requires JSON logs. | [verified] `logger.exception("boom")` output had only timestamp, level, logger and message. | Add the exception type, and a traceback that is redacted as needed. Add one test. |
| 1.4 | **Passwords containing `#` or `/` break startup under Compose**, because `compose.yaml` pastes the raw password into the database URL. | [verified] `a#b` and `a/b` are rejected as invalid URLs; `a@b` happens to work. | Require a URL-safe password in `.env.example`, or pass the parts separately and build the URL with `sqlalchemy.URL.create`. |
| 1.5 | **The integration test's database name does not match the docs.** The test appends `_test` to whatever database you give it, so `devflow_test` becomes `devflow_test_test`, and the suffix guard can never fail on a missing suffix. | [code] `backend/tests/integration/test_migrations.py`; README and `docs/TESTING.md` say you supply the `_test` database. | Use the given name and reject it unless it ends in `_test`. |
| 1.6 | **`/readyz` does blocking filesystem work on every call** (`ScriptDirectory.from_config(...).get_heads()` inside an async handler). | [code] `database.py` | Compute the expected heads once with `functools.cache`. |
| 1.7 | **1-second timeouts apply to all queries**, not only the readiness probe. ADR 0011 proposes a 5 s statement timeout. | [code] `create_database_engine` | Keep tight limits in the probe (it already has `asyncio.timeout(2)`) and use normal engine defaults for queries. |
| 1.8 | **The backend container receives database variables it never reads** (`POSTGRES_PASSWORD` and the other `POSTGRES_*`). | [code] `compose.yaml` | Delete them. |
| 1.9 | **No CI.** It is the remaining Milestone 1 item. | [docs] `PLAN.md` | One GitHub Actions workflow: `uv sync --locked`, Ruff, Pyright, pytest, the PostgreSQL integration test with a service container, and the docs validator. |

## 2. Approval rule contradictions (fix before Milestone 2)

ADR 0010 says rejection or expiry of an approval ends the task as `failed`. These places still say something else. An implementer following them would build the wrong transition function. The validator does not catch this: its lifecycle check mostly tests that state names appear.

| Document | What it says |
|---|---|
| `docs/AGENT_RUNTIME.md` §5.3 diagram | Rejection goes back to Plan; timeout goes to Blocked; `Blocked` is drawn as an end state |
| `docs/AGENT_RUNTIME.md` §10.1 rows 10 and 11 | Rejection: replan or block. Timeout: block |
| `docs/THREAT_MODEL.md` TM-T-01 | Edge list omits `needs_approval → failed` |
| `docs/API_CONTRACTS.md` §4.2 example | `allowed_transitions` omits `failed`; expiry shown as 30 minutes, not 24 hours |
| `ARCHITECTURE.md` §6 step 6 | A decision "resumes or cancels" |
| `docs/DATABASE.md` §3.5 | Calls ADR 0010 Proposed and not binding |

Correct these restatements only. Changing the transition table itself needs your sign-off (ADR 0010).

## 3. Schema and design gaps (fix before writing migrations)

All [docs].

- **Key types conflict.** `tasks.id` is `bigint`, but every `task_id` foreign key in `DATABASE.md` is `uuid`.
- **The `tasks` column table is broken.** The `terminal_reason` section was inserted in the middle of it, leaving `is_terminal`, `correlation_id` and `last_error_code` outside the table.
- **Accepted auth has no schema.** There are no tables for sessions, personal access tokens or password hashes, and the `users`/`tenants` sketch predates ADR 0003. Workspace membership roles are still undefined and block the schema.
- **`Idempotency-Key` has nowhere to be stored**, although the API contract requires a durable record.
- **Nothing owns approval expiry.** No worker job or transaction fires `approval_expired`.
- **Cancelling an unclaimed or paused task may never complete.** The cancellation transaction writes no `outbox` row, and a `queued`, `blocked` or `needs_approval` task has no worker watching it.
- **The API database role cannot do its own writes.** §5.1 has cancellation insert into `task_events`; §7.4 grants the API role no insert there.
- **SSE rules conflict.** Progress events take a gapless sequence number and clients treat gaps as loss (§7.4), but §7.8 allows dropping or merging progress events. Either progress events get no sequence number, or gaps must be allowed.
- **A stale error case remains.** `503 dispatch_unavailable` describes "task persisted but dispatch not recorded", which the single-transaction outbox makes impossible.

## 4. Stale statements

**Decisions already accepted but still shown as open:**

- `DATABASE.md`: §3 (primary key), §3.8 (ADR 0002 and a "dispatched" status), §11.2 (ORM), §12 row 4 versus its own header.
- `API_CONTRACTS.md`: §2 and §10 rows 1–2 (authentication, tenancy).
- `THREAT_MODEL.md`: assumption A10 and §10 questions 1–2.
- `AGENT_RUNTIME.md`: §16 (queue mechanism, approval timeout).
- `DOCUMENTATION_INDEX.md`: §2 "one open gap" and §3 "0002–0010 are proposals".

**Repository state:**

- `PROJECT_CONTEXT.md`, `.agent-state/CURRENT.md` and `ACTIVE-TASK.md` say the refactor is uncommitted on a feature branch. It is merged (PR #4).
- `GEMINI.md` says the repository has documentation only. The validator's check for that claim does not scan `GEMINI.md`.
- `main` is six commits behind `dev`; its one extra commit is the PR #1 merge. Promote when you are ready for a release.

## 5. `ARCHITECTURE.md` updates

- §3: rename "Proposed repository layout" to the current layout; add `tools/`; say where the worker and domain code will live.
- §4: record the chosen PostgreSQL outbox (ADR 0002), and add an authentication/workspace component (ADR 0003) and data access rules (ADR 0011).
- §5: "Initial proposed states" are approved states.
- §6: correct step 6 (section 2 above) and add who fires expiry and cancellation.
- §12: remove decided items; leave providers, retention and sandbox (ADRs 0005, 0006, 0009).
- Link to `docs/PERFORMANCE.md` instead of repeating the budget table.

**Suggestion:** before the worker exists, rename the package `devflow_api` to `devflow`, with `api/`, `domain/` and `worker/` inside one `backend/` project. The worker should not import domain logic from an API package, and the rename is cheapest now.

## 6. Over-engineering audit (ponytail-audit)

- `shrink:` the documents repeat the lifecycle, budgets and repository status many times. Keep one copy each and link to it. [`SPEC.md`, `PERFORMANCE.md`, `.agent-state/CURRENT.md`]
- `yagni:` `DEVFLOW_CSRF_ENABLED` and `DEVFLOW_PASSWORD_HASH=argon2id` are planned settings for values that should never change. A CSRF off switch is also a risk. Do not add them. [`PROJECT_CONTEXT.md`]
- `delete:` `POSTGRES_*` variables on the backend service. [`compose.yaml`]
- `delete:` module-level `app = create_app()`; the CLI builds its own app. [`main.py`]
- `shrink:` readiness errors are caught twice; move the script lookup into the inner `try`. [`database.py`, `health.py`]
- `delete:` completed one-off refactor plans, once you approve archiving. [`docs/superpowers/`]

`net: about -12 code lines, -0 deps possible.` Dependencies are lean.

Also: `graphify-out/` indexes third-party skill folders instead of this code, yet a hook tells agents to query it first. Rebuild it without those folders, or remove it and the `CLAUDE.md` section.

## 7. Suggested order

1. Fix the validator (1.1) and the stale statements it and section 4 expose.
2. Fix `.env` loading, JSON exception logging, the test database name and the Compose items (1.2–1.5, 1.8).
3. Add CI (1.9) and close Milestone 1.
4. Correct the approval restatements (section 2) and the schema gaps (section 3).
5. Decide workspace roles, then start Milestone 2.

## Decisions needed from you

- Workspace membership roles.
- Who fires approval expiry and unclaimed-task cancellation.
- Whether progress events are sequenced.
- ADRs 0005, 0006 and 0009 (needed at Milestone 5, before storing content, and at Milestone 7).

## What was run, and limits

| Check | Result |
|---|---|
| `uv sync --locked`; `uv run --locked pytest -q -p no:cacheprovider` | 15 passed, 1 deselected |
| `ruff check`, `ruff format --check`, `pyright` | Clean |
| `powershell -File tools/validate-docs.ps1` | PASS (unreliable, see 1.1) |
| Fixed copy of the validator, outside the repo | FAIL, 1 defect |
| `docker compose --env-file .env.example config --quiet` | OK |

- Not run: the PostgreSQL integration test, the Docker build and startup, and any performance measurement.
- No formal security audit. The `security-review` skill reviews pending changes and there are none.
- Skills used: ponytail-audit and the session's standing guidance. UI, design, slides and Office document skills do not apply, since there is no frontend. `code-review` on `backend/` is available as a second pass.
- `SPEC.md` and the product documents were read; most of the design documents' future behaviour cannot be checked against code, because that code does not exist.
