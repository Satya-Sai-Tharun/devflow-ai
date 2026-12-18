# Active Task

**Task ID:** AGENT-LIMITS-001
**Status:** Implemented and locally checked.
**Branch/base:** `fix/agent-limitations` from `dev` at `ad727a9`.
**Objective:** Harden the approval resume path in `agent/` and correct stale documentation.
**Scope exclusions:** Running worker, database checkpointer, API wiring, approver authorization, real model adapter, tools.

## Verification on 2026-12-18
- In `agent/`: `uv run pytest` 26 passed; Ruff check and format check clean; Pyright 0 errors.
- `backend/` is unchanged since `192656a`; its earlier local checks were not re-run.
- Not run: CI on GitHub.

## Handoff
- `resume()` rejects a missing or incomplete decision; `expire_if_overdue()` closes a paused task whose window has passed. Nothing calls either yet.
- `decided_by` is recorded, not authorized. Authorization belongs in the API, which has no approval endpoint.
- The checkpointer is in memory. Unresolved owner decisions are in [`../docs/decisions/0013-python-langgraph-agent.md`](../docs/decisions/0013-python-langgraph-agent.md).
- A running worker needs the task and outbox tables (Milestone 2) and task submission with authentication (Milestone 3).
