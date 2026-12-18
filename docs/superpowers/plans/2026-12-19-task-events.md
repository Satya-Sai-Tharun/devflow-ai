# Task Event Stream Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:test-driven-development. Do not commit, merge or push.

**Goal:** `GET /api/v1/tasks/{task_id}/events` over SSE, and `devflow watch TASK_ID`.

**Architecture:** The stream reads stored `task_events` rows and polls PostgreSQL for new ones. No in-memory fan-out, so API restarts and several replicas need nothing extra.

**Tech Stack:** Axum SSE, SQLx. A stream helper crate only if Axum and Tokio cannot do it readably.

**Spec:** `docs/API_CONTRACTS.md` § 7; ADR 0015 (only stored events are sequenced).

## Global Constraints

- Same authentication and workspace rule as `GET /api/v1/tasks/{task_id}`: one shared path. A read token may stream.
- `id` equals the stored `seq`; replay starts at `Last-Event-ID + 1`, in order, without gaps.
- `data` is one line of compact JSON with the common envelope of § 7.1 and § 7.3. No internal `bigint` IDs.
- Heartbeat comment every 15 s of idle time. Open streams are capped; over the cap is refused, not queued.
- No progress events: nothing produces them yet.
- A rule the contract leaves open is implemented the simplest way and marked **Proposed**.

## Review Focus

- A session or token revoked, or membership removed, while a stream is open: the stream ends soon after.
- Another workspace's task: `404`, the same as a missing one.
- `Last-Event-ID` that is malformed, negative or beyond the newest event: `snapshot_required`, never a guess.
- A terminal task: replay, then the stream closes.
- A dropped client: its polling stops and its slot is freed.
- A slow or idle stream holds no database connection between polls.

### Task 1: The endpoint

**Files:** Create `backend/src/events.rs`; modify `backend/src/http.rs`, `backend/src/lib.rs`, `backend/src/auth.rs` as needed; test in `backend/tests/`.

- [ ] Failing tests for every Review Focus line that can be tested, plus replay order, resume after `Last-Event-ID`, and a status change appearing on an open stream after a cancel.
- [ ] See them fail, implement, see them pass.

### Task 2: `devflow watch`

**Files:** `cli/src/main.rs`, `cli/tests/cli.rs`.

- [ ] `devflow watch TASK_ID` prints each event's `data` as one line and exits 0 when the server closes a terminal task's stream. No 30 s overall timeout on this request. Exit non-zero with the usual message on an API error or a dropped stream.
- [ ] Test first, end to end.

### Task 3: Documents

**Files:** `docs/API_CONTRACTS.md` (record what exists), `README.md`, `PLAN.md` Milestone 6, `PROJECT_CONTEXT.md`, `.agent-state/`.

- [ ] Update; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test -- --include-ignored` in `backend/` and `cli/`, and `tools/validate-docs.ps1`: all clean.
