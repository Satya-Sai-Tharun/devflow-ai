# 0013. Agent orchestration in Python with LangGraph

- **Status:** **Accepted** — directed by the project owner on 2026-12-18
- **Date:** 2026-12-18
- **Deciders:** project owner
- **Supersedes / Superseded by:** amends ADR 0012 (orchestration) and ADR 0007 (tooling)
- **Related requirements:** PR-005
- **Related documents:** `ARCHITECTURE.md`, `docs/AGENT_RUNTIME.md`, ADRs 0002, 0005, 0009, 0010

> **Owner decision (2026-12-18):** Build the LangGraph part in **Python**. The API, CLI, migrations and native shell stay as ADR 0012 records them.

## Context

ADR 0012 replaced LangGraph with a state machine written in Rust, because LangGraph has no official Rust version. That made checkpointing, resume and approval pause code the project would own.

## Decision

- Agent orchestration is a LangGraph graph in `agent/`, on Python 3.12, managed with `uv`, checked with `pytest`, Ruff and Pyright.
- Stages are plan, approval gate, execute, verify and report. Task states and `terminal_reason` codes are the ones in `docs/DATABASE.md` and ADR 0010.
- Approval pauses the graph with `interrupt()`. A decision names its `approval_id`; a decision for any other action is ignored. The default window is 24 hours (ADR 0010).
- Only the deterministic mock adapter exists. It makes no network call and has no side effect (ADR 0005 and ADR 0009 were then still Proposed).

## What exists today

A graph with an in-memory checkpointer and tests. There is no running worker process, no database checkpointer and no connection to the Rust API.

## Unresolved decisions

- How accepted tasks reach the Python worker (ADR 0002 names a PostgreSQL outbox; the consumer is not designed).
- Who owns the checkpoint tables. LangGraph's PostgreSQL checkpointer creates its own tables with `setup()`, which conflicts with SQLx migrations being the only schema path.
- Whether the Python worker connects to PostgreSQL directly or through the Rust API.

## Amendment (2026-12-19): the worker and how tasks reach it

**Owner decision 2026-12-19.** The Python worker connects to PostgreSQL directly; it does not call the Rust API.

- Accepted tasks reach it through the `outbox` table (ADR 0002). It claims `dispatch`, `resume` and `cancel` rows with `FOR UPDATE SKIP LOCKED` and a lease, holds no row lock while the graph runs, renews the lease from a separate connection while a job runs (2026-12-19), and marks a row `delivered`, or `dead_letter` at `max_attempts`.
- It writes task state, `task_transitions`, `task_events`, `approvals` and `audit_events` itself, locking the task row first as `backend/src/decisions.rs` does. Its edges and terminal reasons are in `agent/devflow_agent/edges.json`, which a Rust test checks against the transition function.
- An approval's ID is the UUIDv7 the graph stored before pausing; the `approvals` row holds the deadline. Only the worker's sweep of overdue gates expires one: the graph never re-judges a decision the API recorded.
- The first two unresolved decisions above are settled: this amendment, and ADR 0014 (SQLx migrations own the checkpoint tables).
- Lease, poll interval and backoff are **Proposed** values in `agent/devflow_agent/worker.py`. The model was then still the mock (ADR 0005, accepted since). Compose runs the worker as the `worker` service from `agent/Dockerfile` (2026-12-19).

- **Gap closed 2026-12-19:** a dispatch row that dead-letters before its task reaches `running` now ends the task `failed` with `retries_exhausted` (ADR 0010 amendment), instead of leaving it `queued`.

## Alternatives considered

- **Rust state machine (ADR 0012).** One language and one runtime, but checkpoint and resume logic is ours to write. Superseded by the owner's direction.

## Consequences

- A second language, toolchain and, once a worker runs, a second service and container. This adds memory and running cost, which was ADR 0012's motive for Rust.
- State strings are now a contract between Python and Rust.
- The resume entry point must reject a missing decision before calling the graph: LangGraph raises an internal error on `Command(resume=None)`.
- The graph does not check who approves. The caller must authorize the person and must expire a paused task that nobody resumes.

## Verification

From `agent/`: `uv run pytest`, `uv run ruff check .`, `uv run ruff format --check .`, `uv run pyright`.
