# Active Task

**Task ID:** TASK-LIFECYCLE-001
**Status:** Implemented and locally checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/task-lifecycle` from `dev` at `83f7a69`.
**Objective:** The accepted task lifecycle as one Rust transition function (Milestone 2, first part).
**Scope exclusions:** Task schema and migration, approval authorization, retries, API, authentication.

## Verification on 2026-12-18
- `cargo fmt --check` and Clippy clean; `cargo test`: 10 passed, the PostgreSQL migration test ignored.
- Not run: CI on GitHub.

## Handoff
The owner settled roles, cancellation, expiry and event sequencing ([ADR 0015](../docs/decisions/0015-roles-cancellation-expiry-events.md)). Next: the Milestone 2 schema.
