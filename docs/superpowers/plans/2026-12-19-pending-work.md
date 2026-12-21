# Pending Work Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:test-driven-development. Do not commit, merge or push.

**Goal:** Close the pending work that needs no new owner decision.

**Architecture:** One branch per slice, stacked in order, so each can be reviewed and reverted alone.

**Tech Stack:** Rust, Python, PostgreSQL, Docker Compose. No new dependency.

**Spec:** `docs/API_CONTRACTS.md` § 7, `docs/DATABASE.md` § 9, ADR 0006, ADR 0015.

## Global Constraints

- Anything the documents leave open takes the simplest value, marked **Proposed**.
- Every workspace and authentication rule already in force stays.

## Review Focus

- `devflow watch` still exits 0 after a finished task.
- Pruning never touches a task that has not finished, and never leaves a partial event history.
- A cancel claimed by one job thread while another runs the task: `cancelled` is confirmed only when the run has stopped.

### Task 1: Finish the event stream (`feature/stream-completion`)

- [ ] `task.snapshot` at connect only, without `id` or `seq`, built from the same code as `GET /api/v1/tasks/{task_id}`.
- [ ] `last_event_id` query parameter, validated like the header; the header wins.
- [ ] Per-user stream cap beside the global one; one user at the cap does not block another.
- [ ] Write deadline only if it can fire while a client is stalled; otherwise record it as not built and why.

### Task 2: Retention job (`feature/retention`)

- [ ] Operator command `devflow-api prune`, dry run unless `--apply`; prints counts per table; nothing runs it automatically.
- [ ] Windows from `docs/DATABASE.md` § 9.2 and § 9.5 as defaults, changeable by configuration, none under 1 day.
- [ ] Only terminal tasks, measured from `finished_at` (outbox from `delivered_at` or `dead_lettered_at`, audit from `occurred_at`); all of a task's events at once; checkpoints by `thread_id = str(public_id)`; attempts only through the task delete.
- [ ] Bounded batches; one content-free audit row with the counts.
- [ ] Tests: unfinished tasks older than every window survive; checkpoint rows really disappear; a pruned `Last-Event-ID` gets `snapshot_required`.
- [ ] Not included: erasure, per-task event cap, session and token cleanup.

### Task 3: Concurrent jobs (`feature/worker-concurrency`)

- [ ] A fixed, **Proposed** number of job threads, each with its own connection, checkpointer and worker ID; bounded shutdown.
- [ ] A `cancel` job confirms only when no other job of that task holds a live lease.

### Task 4: Review and measure

- [x] Security review of everything added since the token review (reviewer subagent).
- [x] Load test of task reads and submission from a container on a throwaway Compose network, unique `Idempotency-Key` per request; record environment, concurrency, duration, p50, p95, p99 and the exact command in `docs/PERFORMANCE.md`, labelled local.
