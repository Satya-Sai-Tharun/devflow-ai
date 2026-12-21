# Active Task

**As of 2026-12-21:** every task below that says it was merged into `dev` is on `origin/dev`. "Not pushed" and branch names in the entries describe the day they were written.

## ERASURE-001 and SIGNOFF-001 (2026-12-21)

- `devflow-api erase` (SR-23; `docs/superpowers/plans/2026-12-21-erasure.md`). Tests written first and seen to fail to compile.
- Local, Windows 11, throwaway PostgreSQL 17: `backend/` and `cli/` `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --include-ignored`; `agent/` Ruff, Pyright, `pytest` (197 passed); `frontend/` lint, 48 unit tests, build, typecheck, 29 browser tests; `frontend/src-tauri/` fmt, clippy, tests.
- One browser test failed first: a dropped stream reads the task again, so the tab under test did not stay stale. The test now holds that read back; a 5 s delay fails without the change and passes with it.
- Milestones 2, 3, 5 and 6 signed off in `PLAN.md` by reading test names against each bullet, not a line-by-line review of the tests.
- Not run: `devflow-api erase` by hand against a used database; a separate reviewer.

**Task ID:** DESKTOP-001
**Status:** Merged into local `dev` on 2026-12-20 (work order); not pushed.
**Plan:** `docs/superpowers/plans/2026-12-20-desktop-app.md`.

## Verification on 2026-12-20 (DESKTOP-001)
- `backend/` 88, shell (`frontend/src-tauri/`) 8, web 48 unit and 29 browser tests; lint, types, web build.
- The built app, driven through its debugging port against a throwaway API, runner and `qwen2.5-coder:7b`: sign-in through the connect page, task list, new task, live approval, completion, sign-out with the token revoked; no token in web storage; no console errors.
- Security review by the author only: no finding of medium or higher.
- Not run: CI on GitHub (it does not build the shell); a server over `https`; a second machine.

## Earlier: SANDBOX-001
**Status:** Merged into local `dev` on 2026-12-20 (work order); not pushed.
**Plan:** `docs/superpowers/plans/2026-12-20-tool-sandbox.md`.

## Verification on 2026-12-20 (SANDBOX-001)
- `agent/`: Ruff, Pyright, `pytest` 197 passed, including the breakout tests on real Docker. Before the last three commits, which touched only `agent/`: `backend/` 85, `cli/` 9, `frontend/` 35 unit and 29 browser tests, lint, types, build.
- API, worker with `qwen2.5-coder:7b`, runner and `devflow approve` on a throwaway database: the model wrote a script, ran it and answered 5050; audit rows recorded; the sandbox was removed; no file content in the worker log.
- Security review by the author, not a separate reviewer: found and fixed that a coding line or hidden characters could make the run differ from what was shown.
- Not run: CI on GitHub (Docker sandbox tests skip where the image is absent); a Compose run with the runner; the approval screen in a browser with tool content (a render test only).

## Earlier: MODEL-001
**Status:** Merged into local `dev` on 2026-12-19 (work order); not pushed.
**Plan:** `docs/superpowers/plans/2026-12-19-ollama-adapter.md`.

## Verification on 2026-12-19 (MODEL-001)
- `backend/` `cargo test -- --include-ignored` on an empty PostgreSQL 17 database (84 passed), fmt, clippy; `cli/` the same three (9 passed); `agent/` Ruff, Pyright, `pytest` (111 passed); `frontend/` `npm ci`, lint, 34 unit tests, build, typecheck, 29 browser tests; documentation validator.
- API, worker and `devflow` on a throwaway database with `qwen2.5-coder:7b`: a task completed with a 279-character answer in 6 s; a missing model failed `retries_exhausted` after one call; no prompt or answer in the worker log; no checkpoint left. A prompt over the context window was refused (`budget_exhausted`).
- Not run: CI on GitHub; a full Compose run with Ollama (only that a container reaches `host.docker.internal:11434`); a separate reviewer (the diff was reviewed by its author only).

## Previous task: WEB-002

**Task ID:** WEB-002
**Status:** Merged into local `dev` at `cca9070` (owner instruction, 2026-12-19); not pushed. `feature/frontend` is kept.
**Plan:** `docs/superpowers/plans/2026-12-19-web-screens.md`.

## Verification on 2026-12-19 (WEB-002)
- In `frontend/` on Windows 11: `npm test` 33 passed; `npm run lint`, `npm run build` and `npm run typecheck` clean; `npm run e2e -- --trace off` against a throwaway PostgreSQL 17 container 29 passed.
- `cargo test -- --include-ignored` in `backend/` and `cli/`, `cargo clippy --all-targets -- -D warnings` and `cargo fmt --check` in `backend/`: passed. The backend image builds, and its web stage holds no `.env` file.
- An independent review found five defects; they, the minor findings and the items deferred from the foundation review are fixed, with tests except for the dev-server redirect (checked with `curl`), the Docker ignore rule (checked in a build), the dialog backdrop colour and the longer browser-test timeout.
- Not run: CI on GitHub (the `web` job changed); a screen reader; any browser other than Chromium; a re-run of `security-review` after the hardening.
- `security-review` of the branch found nothing at its reporting bar. On the owner's instruction its lesser items were treated as vulnerabilities and fixed: cross-origin changes are refused, inline styles are no longer allowed, a `viewer` no longer sees others' prompts. Its CLI item was wrong: `devflow` already refused plain `http` to any non-loopback host.

## Verification on 2026-12-19, on `dev` after the merge
- `backend/`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --include-ignored` (74 passed). `cli/`: the same three (9 passed). `agent/`: Ruff, Pyright, `pytest` (59 passed, 0 skipped). `frontend/`: `npm ci`, lint, 33 unit tests, build, typecheck, 29 browser tests. Documentation validator.
- A Compose run of PostgreSQL, API and worker on a throwaway project, removed afterwards: migrate, create-user, then in Chromium sign-in, task to completion, approve, reject, retry, cancel, list, token, sign-out; the `devflow` CLI submitted and watched a task with that token. No page errors; no error lines in the API or worker logs; no token, password or prompt in any log.
- Not run: CI on GitHub; a screen reader; Firefox or Safari; `security-review` on the hardening commit.

## Previous task: WEB-001
Web app foundation, merged into local `dev`; not pushed (`docs/superpowers/plans/2026-12-19-web-foundation.md`).

**Task ID:** LIMITS-001
**Status:** On `feature/worker-wakeup` with WAKE-001 and EVIDENCE-004, committed.
**Objective:** submission rate limit, per-task event cap, task deadline and stream lifetime (owner decision, 2026-12-19).

## Verification on 2026-12-19 (LIMITS-001)
- After, on a throwaway PostgreSQL 17 container: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 1 + 5 + 3 + 38 + 0 passed) and `cli/` (3 + 6 passed), `cargo clippy --all-targets -- -D warnings` in both; in `agent/`, `uv run pytest -q` gave 59 passed, Ruff and Pyright clean.
- Each of the five new controls was switched off in turn and its test failed.
- Not run: CI on GitHub; a Compose run; the load test.

**Task ID:** WAKE-001
**Status:** On `feature/worker-wakeup` with EVIDENCE-004, committed.
**Objective:** wake an idle worker when a job is committed (owner decision, 2026-12-19).

## Verification on 2026-12-19 (WAKE-001)
- `test_a_new_job_wakes_an_idle_worker_without_waiting_for_the_poll` failed before the change and passed after it.
- The first measurement showed no change: the release binary had been built without migration `0008`, because Cargo did not watch `migrations/`. `backend/build.rs` fixes that; a probe migration added and removed was picked up by incremental builds, and the Docker image builds.
- After: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 1 + 5 + 3 + 35 + 0 passed) and `cli/` (3 + 5 passed), `cargo clippy --all-targets -- -D warnings` in `backend/`; in `agent/`, `uv run pytest -q` gave 57 passed, Ruff and Pyright clean. Paced queue wait p50 fell from 962 ms to 11 ms (`docs/PERFORMANCE.md`).
- Not run: CI on GitHub; a Compose run; the submission load test.

**Task ID:** EVIDENCE-004
**Status:** On `test/worker-timing`, not committed.
**Objective:** measure queue wait and worker throughput (PR-013) and record the CLI review (PR-014).

## Verification on 2026-12-19 (EVIDENCE-004)
- `tools/measure_worker.py` against a release API and one worker on a throwaway PostgreSQL 17 container: results in `docs/PERFORMANCE.md`; no worker warnings or errors.
- No production code changed. Not run: the test suites; CI on GitHub.

**Task ID:** RESULT-001
**Status:** Merged into `dev`, not pushed.
**Objective:** a completed task's `result` on the snapshot (owner decision, 2026-12-19; `docs/superpowers/specs/2026-12-19-task-result-design.md`).

## Verification on 2026-12-19 (RESULT-001)
- Tests written first and seen to fail.
- After, on a throwaway PostgreSQL 17 container: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 1 + 5 + 3 + 35 + 0 passed) and `cli/` (3 + 5 passed), `cargo clippy --all-targets -- -D warnings` in both; in `agent/`, `uv run pytest -q` gave 56 passed, Ruff and Pyright clean.
- A security check against a running API and worker: results and open points in the design document.
- Not run: CI on GitHub.

**Task ID:** EVIDENCE-003
**Status:** On `test/restart-and-redaction`, not committed.
**Objective:** map the threat-model tests to the tests that exist (NFR-05).

## Verification on 2026-12-19 (EVIDENCE-003)
- `docs/THREAT_MODEL.md` § 8.1 added; it replaces the statement that no security test exists.
- `every_task_route_requires_a_session` now covers the three token routes. On a throwaway PostgreSQL 17 container, `cargo test -- --include-ignored` in `backend/` passed.
- Not run: CI on GitHub.

**Task ID:** EVIDENCE-002
**Status:** On `test/restart-and-redaction` (above `test/evidence-gaps`), not merged, not pushed.
**Objective:** evidence for PR-005 (API restart mid-task) and PR-012 (no secrets in logs).

## Verification on 2026-12-19 (EVIDENCE-002)
- New `backend/tests/logging.rs` and new log assertions in `test_a_model_that_raises_ends_failed`. Each failed when a leak was added to the code on purpose, and passed with the code restored.
- `cargo test --test logging` in `backend/` (1 passed), `cargo clippy --all-targets -- -D warnings`; in `agent/`, `uv run pytest -q` gave 55 passed, Ruff and Pyright clean.
- API restart, by hand on a throwaway PostgreSQL 17 container: a task was submitted, `devflow-api serve` was stopped while the worker was inside a step (8 s), the worker finished alone, and a new `serve` reported the task `completed`.
- Retry code (`POST .../retry`) read for access control and SQL injection: nothing found. This was not the `security-review` skill.
- Not run: CI on GitHub; the full backend and CLI suites (no production code changed).

**Task ID:** EVIDENCE-001
**Status:** On `test/evidence-gaps`, not merged, not pushed.
**Objective:** close two evidence gaps: a worker-kill test (PR-011) and `devflow approve` in the CLI test (PR-014).

## Verification on 2026-12-19 (EVIDENCE-001)
- The worker-kill test found a defect. A worker that died between saving a node's writes and saving the next checkpoint left a job that failed with `unhandled graph outcome` on every retry, until the task failed with `retries_exhausted`. `run_graph` now resumes such a thread.
- `test_a_killed_worker_leaves_a_job_that_another_one_finishes` and `test_a_checkpoint_lost_after_a_nodes_writes_is_recovered` both failed before the fix and passed after it.
- After, on a throwaway PostgreSQL 17 container: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 5 + 3 + 32 + 0 passed) and `cli/` (2 + 5 passed); in `agent/`, with the migrations applied, `uv run pytest -q` gave 55 passed, Ruff and Pyright clean; `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in `cli/`.
- Not run: CI on GitHub.

## Previous task: RETRY-001
**Task ID:** RETRY-001
**Status:** Merged into `dev`, not pushed.
**Objective:** `POST /api/v1/tasks/{task_id}/retry` and `devflow retry`: a failed task runs again as a new linked task (owner decision, 2026-12-19).

## Verification on 2026-12-19 (RETRY-001)
- Tests written first: the new `tasks_api.rs` tests failed with `404`, and `pruning_a_retried_task_leaves_its_retry` failed for the missing column.
- After, on a throwaway PostgreSQL 17 container with an empty `devflow_test`: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 5 + 3 + 32 + 0 passed) and `cli/` (2 + 5 passed); `cargo fmt` and `cargo clippy --all-targets -- -D warnings` in both; `uv run pytest -q` in `agent/` gave 53 passed.
- Not run: CI on GitHub.

## Previous task: RETENTION-002
**Task ID:** RETENTION-002
**Status:** Merged into `dev`.
**Objective:** `devflow-api prune` deletes sessions and access tokens 30 days after they expire or are revoked (owner decision, 2026-12-19).

## Verification on 2026-12-19 (RETENTION-002)
- Test written first: `prune_deletes_credentials_long_after_they_ended` failed with `no count credentials.sessions`.
- After, on a throwaway PostgreSQL 17 container with an empty `devflow_test`: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 4 + 3 + 29 + 0 passed) and `cli/` (2 + 5 passed); `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in `backend/`.
- CI on GitHub passed for `dev` at `9ef5f7d` (run 50445758340, all four jobs). It has not run on this branch.

**Task ID:** SSE-003
**Status:** Merged into `dev`, not pushed.
**Objective:** the write deadline of `docs/API_CONTRACTS.md` § 7.5, left out of SSE-002.

## Verification on 2026-12-19 (SSE-003)
- `backend/tests/listener.rs`: with the deadline disabled, `a_client_that_stops_reading_is_dropped` failed; with it, `cargo test --test listener` gave 2 passed, 0 failed.
- On a throwaway PostgreSQL 17 container: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 2 + 1 + 3 + 3 + 29 + 0 passed) and `cli/` (2 + 5 passed), `cargo clippy --all-targets -- -D warnings` in both; `cargo fmt --check` after formatting the new test; `serve` started and answered `/healthz`.
- Not run: CI on GitHub; a stalled event stream against a running server; the load test again with the new socket wrapper.

## Previous task: REVIEW-LOAD-001
**Status:** Merged into `dev` at `e1f8f0a`, not pushed.
**Objective:** Task 4 of `docs/superpowers/plans/2026-12-19-pending-work.md`: a review of the batch and a local load test.

The pending-work batch is six commits on stacked branches above `dev`: milestone status, stream completion, retention, worker concurrency, two Compose fixes, load test. This record is committed on top.

## Verification on 2026-12-19 (REVIEW-LOAD-001)
- A reviewer subagent reviewed `65293ee..1dd7420` read-only: no defect of medium severity or higher, two low findings, both fixed in `52a9216`. The `security-review` skill was not run on this batch, and the two commits after `1dd7420` were not reviewed.
- Load test of task reads and submission: results, setup and limits in `docs/PERFORMANCE.md`.
- Compose run on a throwaway project: with 300 tasks queued, the worker was stopped with 4 running; it exited 0 in under 1 s with none left running, and after a restart all 300 completed with no error line in its log. The mock model's steps are short, so a step outlasting the 30 s wait was not exercised.
- `docker compose config` shows a `DEVFLOW_RETAIN_*_DAYS` value from the env file reaching the backend; unset ones stay unset.
- Not run: CI on GitHub.

## Previous task: WORKER-002
**Task ID:** WORKER-002
**Status:** Committed at `1dd7420`.
**Branch/base:** `feature/worker-concurrency` from `8e71c52`.
**Objective:** Task 3 of `docs/superpowers/plans/2026-12-19-pending-work.md`: job threads with a bounded shutdown; a `cancel` job confirms only when no other job of the task holds a live lease.
**Scope exclusions:** retries as new attempts, real models, commit, merge, push.

## Verification on 2026-12-19 (WORKER-002)
- Tests written first. The race test (thread A mid-step, thread B claims the `cancel` job) failed with the code unchanged: B confirmed `cancelled` while A was still running. The `serve` tests first failed at import.
- After: on the throwaway PostgreSQL 17 container, with `0001` to `0006` applied to `devflow_test`, `uv run pytest -q` in `agent/` gave 53 passed; `uv run ruff check .`, `uv run ruff format --check .` and `uv run pyright` clean.
- Behaviour change: a cancel of a task whose worker died is confirmed only after that worker's lease expires; `test_a_cancel_intent_ends_a_task_whose_worker_died` now expires the lease first.
- Job threads (4), shutdown wait (30 s) and the cancel deferral (`BACKOFF_SECONDS`) are **Proposed** values.
- Not run: CI on GitHub; a Compose run; the Rust tests (no Rust file changed).

## Previous task: RETENTION-001
**Status:** Implemented and checked locally; not committed at the time.
**Branch/base:** `feature/retention` from `209c783`.
**Objective:** Task 2 of `docs/superpowers/plans/2026-12-19-pending-work.md`: `devflow-api prune`, a dry run unless `--apply` (`docs/DATABASE.md` § 9.6).
**Scope exclusions:** erasure, the per-task event cap, session and token cleanup, scheduling, commit, merge, push.

## Verification on 2026-12-19 (RETENTION-001)
- Tests written first: `backend/tests/retention.rs` (3 tests) and `a_pruned_last_event_id_asks_for_a_snapshot` in `tasks_api.rs`. Before the module existed, `cargo test --no-run` failed: `devflow_api::retention` unresolved.
- After: on the throwaway PostgreSQL 17 container, with `devflow_test` dropped and recreated empty, `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 1 + 3 + 3 + 29 passed) and `cli/` (2 + 5 passed); `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in both.
- `devflow watch` of a pruned task: the new step in `cli/tests/cli.rs` failed first ("the event stream dropped before the task finished"); `watch` now also ends successfully on a terminal `task.snapshot` with nothing after it.
- Mutation check: with checkpoints matched on the unhyphenated ID, both retention database tests failed; restored.
- `cargo run -- prune` and `prune --apply` on the migrated `devflow_test`: counts printed, one `retention.pruned` audit row; `DEVFLOW_RETAIN_TASKS_DAYS=0` and `prune --force` exit 1. `devflow_test` was then dropped and recreated empty.
- Not run: CI on GitHub; a large data set; a run interrupted part-way.

## Previous task: SSE-002
**Status:** Committed at `209c783`.
**Branch/base:** `feature/stream-completion` from `dev` at `ada14a3`, on top of its own commit `695f466`.
**Objective:** Task 1 of `docs/superpowers/plans/2026-12-19-pending-work.md`: `task.snapshot` at connect, a `last_event_id` query parameter, a per-user stream cap, and a decision on the write deadline.
**Scope exclusions:** progress events, stream rate limits, event retention, commit, merge, push.

## Verification on 2026-12-19 (SSE-002)
- Tests written first. The stream test helper now requires a first `task.snapshot` without `id`, `seq` or `event_id` that equals `GET /api/v1/tasks/{task_id}`. With the code unchanged, `cargo test --test tasks_api -- --include-ignored` gave 21 passed, 7 failed, all 7 at that check.
- After the implementation, on the throwaway PostgreSQL 17 container: `cargo test -- --include-ignored` in `backend/` (1 + 0 + 8 + 1 + 3 + 28 passed) and `cli/` (2 + 5 passed); `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in both.
- New tests: the query parameter resumes and the header wins over it, in both directions; one user at the per-user cap does not block another, a dropped stream frees its per-user slot, and every user at their cap fills the process cap.
- The write deadline is not built: a timer inside the stream cannot fire while hyper has stopped polling the body for a stalled client (`docs/API_CONTRACTS.md` § 4.3).
- Not run: CI on GitHub; a real stalled TCP client.

## Previous task: WORKER-001
Merged into `dev` at the owner's request, not pushed. Branch/base: `feature/worker` from `dev` at `c980579`. Objective: a Python worker that runs accepted tasks through the LangGraph graph, writing PostgreSQL directly (plan: `docs/superpowers/plans/2026-12-19-worker.md`; ADR 0013 amendment of 2026-12-19).

## Verification on 2026-12-19 (Tasks 2 and 3)
- Tests written first. With the new tests in place and the code unchanged, `uv run pytest` in `agent/` could not import `sweep` from `devflow_agent.worker`, and `tests/test_graph.py` had 2 failures (approval ID not UUIDv7; no `[approval]` switch).
- After the implementation, with `devflow_test` dropped, recreated and migrated with `0001` to `0006` in order in a throwaway PostgreSQL 17 container: `CI=true uv run pytest -rs` in `agent/` gave 45 passed, 0 skipped. With `CI=true` and no database URL, collection fails instead of skipping.
- `uv run ruff format --check .`, `uv run ruff check .` and `uv run pyright` in `agent/`: clean.
- End to end on a scratch database: `devflow-api migrate`, `create-user`, `serve` on port 58100, the worker, `devflow login`, `submit` and `watch` (exit 0, task completed); then an `[approval]` task reached `needs_approval`, `devflow approve` and `watch` exited 0, task completed. The worker log held no prompt text. All started processes were stopped and the scratch database dropped.
- Not run: CI on GitHub; the Rust tests (no Rust file changed on this branch since Task 1); a worker step longer than the lease.

## Follow-ups on 2026-12-19 (plan `docs/superpowers/plans/2026-12-19-worker-followups.md`), since merged
- `queued → failed` with `retries_exhausted` (owner-approved; ADR 0010 amendment): `backend/src/task.rs`, `edges.json`, `give_up` in `worker.py`. A lease heartbeat thread with its own connection. A `worker` service in `compose.yaml` from `agent/Dockerfile`; the worker waits, instead of exiting, while tables are missing.
- Red first: `cargo test --test task` failed 2 tests with the new edge in the tests and `edges.json`; the queued dead-letter test, the long-step lease test (a second worker claimed the row) and the missing-migration loop test (`UndefinedTable`) each failed before their fix.
- After: on a throwaway PostgreSQL 17 container, `cargo test -- --include-ignored` in `backend/` (1 + 8 + 1 + 3 + 27 passed) and `cli/` (2 + 5 passed); `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in both; in `agent/`, `uv run pytest -rs` 49 passed, Ruff and Pyright clean; documentation validator `RESULT: PASS`.
- Compose check, project `devflow-fixcheck`, password `p#w/d@x%41z`, host ports 55433 and 58000: the worker ran as `10001:10001` with no published port and logged that it was waiting; after `migrate`, `create-user`, `devflow login` and `submit`, the task was `completed` within 3 s with 0 worker restarts. That project's containers, images and volume were removed.
- Not run: CI on GitHub; a heartbeat connection lost mid-step.

## Earlier task
SSE-001 is merged into `dev`.

## Handoff
`agent/devflow_agent/worker.py` holds the worker. Lease, poll interval and backoff are **Proposed** values. The approval scope of the mock model's gated step is `demo:no_side_effect`.

## SHADCN-001 (2026-12-21)
The web app moved to shadcn/ui parts (`docs/superpowers/specs/2026-12-21-shadcn-design.md`). Local run: lint and typecheck clean, 48 unit and 32 browser tests green.

## MCP-001 (2026-12-21)
MCP tools through the gateway, runner and approval gate (`docs/superpowers/specs/2026-12-21-mcp-design.md`). Local run: 228 agent cases green with a throwaway database and Docker; one end-to-end task with `qwen2.5-coder:7b` made one approved MCP call and then failed verification.

## RETRIEVAL-001 (2026-12-21)
Workspace files and the `search_files` tool (`docs/superpowers/specs/2026-12-21-retrieval-design.md`): migration 0015, API, CLI, web Files page, agent. Local run: Rust, CLI, 236 agent, 48 web unit and 33 browser tests green; three real `qwen2.5-coder:7b` search tasks completed verified.

## HARDENING-001 (2026-12-21)
Tool latency (`docs/PERFORMANCE.md`) and an author review with three fixes (`docs/superpowers/specs/2026-12-21-hardening-review.md`).

## RELEASE-001 (2026-12-21)
Before promoting `dev`: corrected the state statements in `docs/DEPLOYMENT.md`, `docs/THREAT_MODEL.md`, `PROJECT_CONTEXT.md` and `CURRENT.md`, added `CHANGELOG.md`, and wrote a backup and restore procedure with `tools/restore-drill.sh`, which exited 0 on this machine. No tag, pull request or change to `main`.

## DBROLES-001 (2026-12-21, issue #7)
Limited database roles (`docs/superpowers/specs/2026-12-21-database-roles-design.md`): migration 0017, `migrate` sets the passwords, Compose `admin` service, restore creates the roles. Local run: the Rust and agent suites under the limited roles and `tools/restore-drill.sh` succeeded; removing one grant made API and worker tests fail.

## VERIFY-001 (2026-12-21, issue #6, SR-20)
Verification by executed checks (`docs/superpowers/specs/2026-12-21-executed-verification-design.md`): optional `check` on submit (API, CLI, web), migration 0018, run in the task sandbox; the model no longer judges its answer. Local run: Rust, CLI, agent (with Docker), web unit and 34 browser tests passed; documentation validator passed. Real model: 42 of 44 tasks passed their check, 0 wrong ones verified (`docs/PERFORMANCE.md`).
