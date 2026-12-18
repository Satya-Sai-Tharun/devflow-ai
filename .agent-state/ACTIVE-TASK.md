# Active Task

**Task ID:** API-CANCEL-APPROVE-001
**Status:** Implemented and locally checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/api-cancel-approve` from `dev`.
**Objective:** `POST .../cancel` and `POST .../approval` (ADR 0010, ADR 0015), migration 0005.
**Scope exclusions:** Personal access tokens, CLI, SSE, rate limits, worker, approval expiry.

## Verification on 2026-12-18
- On PostgreSQL 17, `cargo test -- --include-ignored`: 27 passed (8 config and health, 1 migration, 2 lifecycle, 16 API). Format and Clippy clean.
- Not run: agent tests (no agent code changed), live smoke test, CI on GitHub, security review, load test.

## Handoff
Next slices: personal access tokens with the CLI, then SSE and the worker. The worker must lock the task row before writing events, and must expire only gates whose task is `needs_approval`.
