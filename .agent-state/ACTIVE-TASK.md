# Active Task

**Task ID:** TASK-SCHEMA-001
**Status:** Implemented and locally checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/task-schema` from `dev`.
**Objective:** Record the accepted retention policy (ADR 0006) and add the Milestone 2 core tables.
**Scope exclusions:** Task repository code, API, authentication, sessions and tokens, retention job, database roles.

## Verification on 2026-12-18
- Migration test on an empty PostgreSQL 17 database: passed, including the schema rule checks.
- `cargo fmt --check` and Clippy clean; `cargo test`: 10 passed. Agent: 31 passed with the database.
- Not run: CI on GitHub.

## Handoff
An applied migration is never edited; change the schema with a new file. Once per clone run `git config core.hooksPath .githooks`.
