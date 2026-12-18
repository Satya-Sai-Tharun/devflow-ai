# Active Task

**Task ID:** AGENT-GRAPH-001
**Status:** Implemented and locally checked.
**Branch/base:** `feature/langgraph-worker` from `192656a`, to be merged into `dev` at the owner's request.
**Objective:** Build the LangGraph orchestration in Python (ADR 0013).
**Scope exclusions:** Running worker, database checkpointer, API wiring, real model adapter, tools.

## Verification on 2026-12-18
- In `agent/`: `uv run pytest` 16 passed; Ruff check and format check clean; Pyright 0 errors.
- `backend/` is unchanged since `192656a`; its earlier local checks were not re-run.
- Not run: CI on GitHub.

## Handoff
Unresolved decisions are listed in [`../docs/decisions/0013-python-langgraph-agent.md`](../docs/decisions/0013-python-langgraph-agent.md). Earlier open items are in [`../docs/reviews/2026-12-18-architecture-gaps.md`](../docs/reviews/2026-12-18-architecture-gaps.md). An existing `.env` needs `postgres://` in place of `postgresql+asyncpg://`.
