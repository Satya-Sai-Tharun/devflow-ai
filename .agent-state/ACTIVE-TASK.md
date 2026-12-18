# Active Task

**Task ID:** API-AUTH-TASKS-001
**Status:** Implemented and locally checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/api-auth-tasks` from `dev`.
**Objective:** First slice of Milestone 3: accounts, sessions, task submit, read and list (ADR 0016).
**Scope exclusions:** Personal access tokens, CLI, cancel, approve, SSE, rate limits, worker.

## Verification on 2026-12-18
- On PostgreSQL 17, `cargo test -- --include-ignored`: 20 passed (8 config and health, 1 migration, 2 lifecycle, 9 API). Format and Clippy clean.
- Live smoke test: `create-user`, sign-in and submit returned `202`; an unauthenticated submit returned `401`; no password or task text in the log.
- Agent: 31 passed. Not run: CI on GitHub, security review, load test.

## Handoff
Next slices: cancel and approve, then personal access tokens with the CLI, then SSE and the worker.
