# Active Task

**Task ID:** REVIEW-FOLLOWUPS-001
**Status:** Checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `docs/review-followups` from `dev` at `33a75a5`.
**Objective:** Close what is open from `docs/reviews/2026-12-18-repository-review.md` (plan: `docs/superpowers/plans/2026-12-19-review-followups.md`): Compose passes the database password through `PGPASSWORD`, and stale documentation is corrected.
**Scope exclusions:** Code changes, owner decisions, push.

## Verification on 2026-12-19
- `docker compose --env-file .env.example config --quiet`: exit 0.
- `powershell -File tools/validate-docs.ps1`: `RESULT: PASS`.
- Not run: Compose startup (the Docker daemon is not running), `cargo` tests, agent tests.

## Previous task
API-CANCEL-APPROVE-001 (cancel and approval, migration 0005) is merged into `dev`. Its `cargo test` results are in Git history at `33a75a5`.

## Handoff
Next slices: personal access tokens with the CLI, then SSE and the worker. The worker must lock the task row before writing events, and must expire only gates whose task is `needs_approval`.
