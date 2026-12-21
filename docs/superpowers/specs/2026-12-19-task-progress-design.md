# Task progress: the current stage

**Date:** 2026-12-19 · **Milestone:** 6 (publish progress) · **Requirement:** PR-006

## Goal

While a task runs, the web page and `devflow watch` show which stage the agent is in:
planning, executing or verifying.

## Approaches

1. **Current stage in a `tasks.stage` column, read by the stream's existing 1 s poll (chosen).**
   Works across restarts and replicas with no new machinery. A stage shorter than one poll
   interval can be missed, which `docs/API_CONTRACTS.md` § 7.8 allows.
2. `pg_notify` from the worker and a listener in the API that fans out to streams. Catches
   every stage, but adds a connection, a broadcast channel and reconnect handling for an
   advisory value.

## Design

- Migration `0010`: `tasks.stage`, `NULL` or one of `planning`, `executing`, `verifying`.
- The worker writes it as each graph node starts, only while the task is `running`. A new
  attempt clears it. It changes no state, `updated_at` or `version`, and adds no event row.
- `GET /api/v1/tasks/{task_id}` and `task.snapshot` carry `progress`: `{"stage": …}` while
  running with a known stage, otherwise `null`.
- An open stream sends `task.progress` (`stage`) when the stage changes. It has no `id` and
  no `seq` and is not replayed (ADR 0015).
- The web page names the stage. The CLI already prints every event.

## Not included

Percentages, messages, `coalesced_count`, stage history and a progress bar: nothing measures
them yet. The poll already limits the rate to one progress event per second per stream.
