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
- Only the deterministic mock adapter exists. It makes no network call and has no side effect (ADR 0005 and ADR 0009 remain Proposed).

## What exists today

A graph with an in-memory checkpointer and tests. There is no running worker process, no database checkpointer and no connection to the Rust API.

## Unresolved decisions

- How accepted tasks reach the Python worker (ADR 0002 names a PostgreSQL outbox; the consumer is not designed).
- Who owns the checkpoint tables. LangGraph's PostgreSQL checkpointer creates its own tables with `setup()`, which conflicts with SQLx migrations being the only schema path.
- Whether the Python worker connects to PostgreSQL directly or through the Rust API.

## Alternatives considered

- **Rust state machine (ADR 0012).** One language and one runtime, but checkpoint and resume logic is ours to write. Superseded by the owner's direction.

## Consequences

- A second language, toolchain and, once a worker runs, a second service and container. This adds memory and running cost, which was ADR 0012's motive for Rust.
- State strings are now a contract between Python and Rust.
- The resume entry point must reject a missing decision before calling the graph: LangGraph raises an internal error on `Command(resume=None)`.
- The graph does not check who approves. The caller must authorize the person and must expire a paused task that nobody resumes.

## Verification

From `agent/`: `uv run pytest`, `uv run ruff check .`, `uv run ruff format --check .`, `uv run pyright`.
