# Active Task

**Task ID:** AGENT-CKPT-001
**Status:** Implemented and locally checked; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/postgres-checkpointer` from `dev` at `71c7d75`.
**Objective:** Durable agent checkpoints in PostgreSQL (ADR 0014).
**Scope exclusions:** Running worker, API wiring, approver authorization, real model adapter, tools, pruning, database roles.

## Verification on 2026-12-18
- Migration test on an empty PostgreSQL 17 database: passed. `cargo fmt --check`, Clippy and 8 `cargo test` tests: passed.
- Checkpoint tables from the migration and from LangGraph `setup()`: identical `pg_dump --schema-only` output.
- In `agent/`: 31 passed with the database; 27 passed and 4 skipped without. Ruff and Pyright clean.
- Not run: CI on GitHub.

## Handoff
Open items are listed in [`../docs/decisions/0014-agent-checkpoint-storage.md`](../docs/decisions/0014-agent-checkpoint-storage.md). A running worker still needs the task and outbox tables (Milestone 2) and authenticated task submission (Milestone 3).
