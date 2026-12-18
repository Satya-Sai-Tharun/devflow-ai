# Active Task

**Task ID:** API-ACCESS-TOKENS-001
**Status:** Implemented, checked and security reviewed (no findings); merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/access-tokens` from `dev` at `eedbacd`.
**Objective:** Scoped, revocable personal access tokens (plan: `docs/superpowers/plans/2026-12-19-access-tokens.md`; owner decision 2026-12-19: scopes `read` and `write`, at most 90 days).
**Scope exclusions:** The Rust CLI, SSE, push, merge.

## Verification on 2026-12-19
- New tests in `backend/tests/tasks_api.rs` run before the code existed: 4 failed, 16 passed.
- `cargo test -- --include-ignored` against a throwaway PostgreSQL 17 container: 31 passed, 0 failed (api 8, migrations 1, task 2, tasks_api 20).
- `cargo fmt --check`: clean. `cargo clippy --all-targets -- -D warnings`: clean.
- `powershell -File tools/validate-docs.ps1`: `RESULT: PASS`.
- Not run: Compose, agent tests, CI.

## Previous task
REVIEW-FOLLOWUPS-001 is merged into `dev`.

## Handoff
Next slices: the Rust CLI using these tokens, then SSE and the worker. The migration test needs an empty `devflow_test` database, so a rerun needs it recreated.
