# 0019. One Rust engine in place of the Python worker

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner
- **Supersedes:** 0013, 0014

## Context

The API is Rust and the agent is a separate Python program using LangGraph. A desktop download would have to carry a Python runtime, and two programs write the same task state.

## Decision

1. A Rust library, `engine/`, holds the task lifecycle, storage, providers, tools and agent loop.
2. The desktop app and the CLI link to it directly. There is no HTTP API between them.
3. LangGraph is dropped. The conversation and every tool call are saved as they happen, and a stopped task continues from those rows.
4. `backend/` and `agent/` are frozen now and removed in [M5](../milestones/M5-desktop.md) task 5.7. Tag `v0.2.0` keeps them.

## Alternatives considered

- **Bundle Python.** Reuses about 2,350 working lines, but makes the download larger and signing and updating harder.
- **Keep an HTTP API on localhost.** Adds a port, authentication and a second contract with one client on each side.

## Consequences

- The agent is written again. What carries over is behaviour: the lifecycle in `backend/src/task.rs`, and the crash, approval and cancellation cases in `agent/tests/`.
- One language for the engine and one place that changes task state.

## Verification

[M1](../milestones/M1-engine.md) and [M4](../milestones/M4-agent.md).
