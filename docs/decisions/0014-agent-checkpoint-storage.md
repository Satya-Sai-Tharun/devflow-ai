# 0014. Durable agent checkpoints in PostgreSQL

- **Status:** **Accepted** — approved by the project owner on 2026-12-18
- **Date:** 2026-12-18
- **Deciders:** project owner
- **Supersedes / Superseded by:** resolves two items ADR 0013 left unresolved
- **Related requirements:** PR-005
- **Related documents:** `docs/DATABASE.md`, `docs/THREAT_MODEL.md`, ADRs 0002, 0008, 0013

> **Owner decision (2026-12-18):** The Python agent connects to PostgreSQL directly, and SQLx migrations own its checkpoint tables.

## Context

A paused task must survive a restart. LangGraph's PostgreSQL checkpointer can create its own tables with `setup()`, which would give the schema a second way to change.

## Decision

- The agent uses `langgraph-checkpoint-postgres` through `devflow_agent.checkpoint.postgres_checkpointer`.
- `backend/migrations/0002_langgraph_checkpoints.sql` creates the tables. Production code never calls `setup()`.
- The library version is capped below 3.4. A test fails if its migration list changes.
- Checkpoints are deserialized in strict mode, so a stored row cannot make the agent rebuild an arbitrary Python type.

## Alternatives considered

- **Let LangGraph run `setup()`.** Less work on upgrade, but two owners of one schema.
- **Reach the database through the Rust API.** Needs a custom checkpointer and API endpoints that do not exist.

## Consequences

- Upgrading the library may need a new SQLx migration.
- These tables follow the library's identity design, not ADR 0008, and have no workspace column. Only the agent should read or write them, and `thread_id` should be the task's public UUID.
- Still open: a least-privilege database role, pruning (`docs/DATABASE.md` §9.5), integrity protection of stored checkpoints, and how tasks reach the agent.

## Verification

On 2026-12-18 with PostgreSQL 17: the table definitions from the SQLx migration and from `setup()` matched under `pg_dump --schema-only`, and `agent/tests/test_postgres.py` resumed and expired paused tasks with a new connection.
