# Active Task

**Task ID:** SSE-001
**Status:** Implemented and checked locally; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/task-events` from `dev` at `6515992`.
**Objective:** `GET /api/v1/tasks/{task_id}/events` over SSE and `devflow watch TASK_ID` (plan: `docs/superpowers/plans/2026-12-19-task-events.md`).
**Scope exclusions:** progress events, `task.snapshot`, the `last_event_id` query parameter, retention, rate limits, commit, merge, push.

## Verification on 2026-12-19
- Tests written first. `cargo test --test tasks_api -- --include-ignored stream every_task` in `backend/`, with the route still missing: 6 of 6 failed. In `cli/`, `cargo test -- --include-ignored` before `watch` existed: `a_stream_that_drops_before_the_task_ends_fails` and `the_cli_drives_the_api` failed.
- After the implementation, with `devflow_test` dropped and recreated in a throwaway PostgreSQL 17 container:
  - `cargo test -- --include-ignored` in `backend/`: 38 passed, 0 failed (1 unit, 8 api, 1 migration, 2 task, 26 tasks_api).
  - The same command in `cli/`: 7 passed, 0 failed.
- `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` in `backend/` and `cli/`: clean.
- Not run: the 15 s heartbeat (it is configured, not tested), CI on GitHub, Compose, agent tests, a smoke run of the real binaries.

## Previous task
CLI-001 is merged into `dev`.

## Handoff
`backend/src/events.rs` holds the stream. Open decisions are marked **Proposed** in `docs/API_CONTRACTS.md` § 4.3.
