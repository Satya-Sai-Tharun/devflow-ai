# Active Task

**Task ID:** WORKER-001
**Status:** Implemented and checked locally; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/worker` from `dev` at `c742aac`.
**Objective:** A Python worker that runs accepted tasks through the LangGraph graph, writing PostgreSQL directly (plan: `docs/superpowers/plans/2026-12-19-worker.md`; ADR 0013 amendment of 2026-12-19).
**Scope exclusions:** a Compose worker service and Python Dockerfile, real models, tools, retries as new attempts, commit, merge, push.

## Verification on 2026-12-19 (Tasks 2 and 3)
- Tests written first. With the new tests in place and the code unchanged, `uv run pytest` in `agent/` could not import `sweep` from `devflow_agent.worker`, and `tests/test_graph.py` had 2 failures (approval ID not UUIDv7; no `[approval]` switch).
- After the implementation, with `devflow_test` dropped, recreated and migrated with `0001` to `0006` in order in a throwaway PostgreSQL 17 container: `CI=true uv run pytest -rs` in `agent/` gave 45 passed, 0 skipped. With `CI=true` and no database URL, collection fails instead of skipping.
- `uv run ruff format --check .`, `uv run ruff check .` and `uv run pyright` in `agent/`: clean.
- End to end on a scratch database: `devflow-api migrate`, `create-user`, `serve` on port 58100, the worker, `devflow login`, `submit` and `watch` (exit 0, task completed); then an `[approval]` task reached `needs_approval`, `devflow approve` and `watch` exited 0, task completed. The worker log held no prompt text. All started processes were stopped and the scratch database dropped.
- Not run: CI on GitHub; the Rust tests (no Rust file changed on this branch since Task 1); a worker step longer than the lease.

## Follow-ups on 2026-12-19 (plan `docs/superpowers/plans/2026-12-19-worker-followups.md`), not committed
- `queued → failed` with `retries_exhausted` (owner-approved; ADR 0010 amendment): `backend/src/task.rs`, `edges.json`, `give_up` in `worker.py`. A lease heartbeat thread with its own connection. A `worker` service in `compose.yaml` from `agent/Dockerfile`; the worker waits, instead of exiting, while tables are missing.
- Red first: `cargo test --test task` failed 2 tests with the new edge in the tests and `edges.json`; the queued dead-letter test, the long-step lease test (a second worker claimed the row) and the missing-migration loop test (`UndefinedTable`) each failed before their fix.
- After: on a throwaway PostgreSQL 17 container, `cargo test -- --include-ignored` in `backend/` (1 + 8 + 1 + 3 + 27 passed) and `cli/` (2 + 5 passed); `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in both; in `agent/`, `uv run pytest -rs` 49 passed, Ruff and Pyright clean; documentation validator `RESULT: PASS`.
- Compose check, project `devflow-fixcheck`, password `p#w/d@x%41z`, host ports 55433 and 58000: the worker ran as `10001:10001` with no published port and logged that it was waiting; after `migrate`, `create-user`, `devflow login` and `submit`, the task was `completed` within 3 s with 0 worker restarts. That project's containers, images and volume were removed.
- Not run: CI on GitHub; a heartbeat connection lost mid-step.

## Previous task
SSE-001 is merged into `dev`.

## Handoff
`agent/devflow_agent/worker.py` holds the worker. Lease, poll interval and backoff are **Proposed** values. The approval scope of the mock model's gated step is `demo:no_side_effect`.
