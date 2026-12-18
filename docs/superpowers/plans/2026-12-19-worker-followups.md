# Worker Follow-ups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:test-driven-development. Do not commit, merge or push.

**Goal:** Close the two open worker review findings, then run the worker in Compose.

**Architecture:** A new lifecycle edge for work that never started, a lease heartbeat beside the running step, and a second container built from `agent/`.

**Tech Stack:** Python 3.12, `psycopg` 3, Rust, Docker Compose. No new dependency.

**Spec:** `docs/superpowers/plans/2026-12-19-worker.md`, `SPEC.md` task lifecycle.

## Global Constraints

The six constraints of the worker plan still apply.

## Review Focus

- A step longer than the lease: no second worker claims it.
- The heartbeat losing the lease, or its connection: the job writes nothing further.
- A cancel racing the new `queued→failed` edge: one terminal state, gapless `seq`.
- The worker container starting before migrations ran: it recovers without manual action and does not spin.

### Task 1: `queued → failed`

Owner approved 2026-12-19: a task whose dispatch dead-letters before it starts ends `failed` with `retries_exhausted`.

- [ ] Failing tests (Python: dispatch that dead-letters on a queued task; Rust: the edge is legal only with that reason).
- [ ] Implement in `backend/src/task.rs`, `edges.json`, `worker.py`; record a dated amendment to ADR 0010 and update every document that lists the transitions (`SPEC.md` first).

### Task 2: Lease heartbeat

- [ ] Failing test: a step that outlasts a short lease is not claimable by a second worker and runs once.
- [ ] Renew the lease from a thread with its own connection while a job runs; stop it when the job ends.

### Task 3: Compose worker service

**Files:** `agent/Dockerfile`, `compose.yaml`, `.dockerignore` as needed.

- [ ] Non-root image from the locked dependencies; password through `PGPASSWORD`, not the URL; no published port.
- [ ] Verify with a throwaway Compose project and a password containing `#/@%`: migrate, submit, the task completes. Remove only that project's containers and volume.
- [ ] Update `README.md`, `docs/DEPLOYMENT.md`, `ARCHITECTURE.md`, `.agent-state/`; validator `RESULT: PASS`.
