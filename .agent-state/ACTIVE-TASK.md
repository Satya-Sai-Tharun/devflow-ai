# Active Task

**Task ID:** WORKER-001
**Status:** Implemented and checked locally; committed on `feature/worker`, not merged.
**Branch/base:** `feature/worker` from `dev` at `c742aac`.
**Objective:** A Python worker that runs accepted tasks through the LangGraph graph, writing PostgreSQL directly (plan: `docs/superpowers/plans/2026-12-19-worker.md`; ADR 0013 amendment of 2026-12-19).
**Scope exclusions:** a Compose worker service and Python Dockerfile, real models, tools, retries as new attempts, commit, merge, push.

## Verification on 2026-12-19 (Tasks 2 and 3)
- Tests written first. With the new tests in place and the code unchanged, `uv run pytest` in `agent/` could not import `sweep` from `devflow_agent.worker`, and `tests/test_graph.py` had 2 failures (approval ID not UUIDv7; no `[approval]` switch).
- After the implementation, with `devflow_test` dropped, recreated and migrated with `0001` to `0006` in order in a throwaway PostgreSQL 17 container: `CI=true uv run pytest -rs` in `agent/` gave 45 passed, 0 skipped. With `CI=true` and no database URL, collection fails instead of skipping.
- `uv run ruff format --check .`, `uv run ruff check .` and `uv run pyright` in `agent/`: clean.
- End to end on a scratch database: `devflow-api migrate`, `create-user`, `serve` on port 58100, the worker, `devflow login`, `submit` and `watch` (exit 0, task completed); then an `[approval]` task reached `needs_approval`, `devflow approve` and `watch` exited 0, task completed. The worker log held no prompt text. All started processes were stopped and the scratch database dropped.
- Not run: CI on GitHub; the Rust tests (no Rust file changed on this branch since Task 1); a worker step longer than the lease.

## Previous task
SSE-001 is merged into `dev`.

## Handoff
`agent/devflow_agent/worker.py` holds the worker. Lease, poll interval and backoff are **Proposed** values. The approval scope of the mock model's gated step is `demo:no_side_effect`.
