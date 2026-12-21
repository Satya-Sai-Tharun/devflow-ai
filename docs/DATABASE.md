# Database Design Specification

## 1. Status and scope

**Status:** The product data model below is a design specification, partly built. SQLx migrations `0001` to `0005` under `backend/migrations/` create the core, sign-in and agent checkpoint tables; `0013` adds `native_codes` (hashed one-time codes of the desktop sign-in) ([ADR 0012](decisions/0012-rust-backend-and-tauri-clients.md)). The local development database is not a production deployment.

Every table, column, constraint, index, trigger, policy, and window below is a **Proposed design to be implemented**, except what the migrations create (see the two "(implemented)" subsections of §3) and what an Accepted ADR decides. No SQL block is a migration; each is an **illustrative DDL sketch**. Nothing here is a claim about deployed state or measured behavior.

**Scope of ownership.** This document is authoritative for the data model, migrations, indexing rationale, connection pooling, retention/deletion, backup/restore requirements, and data ownership. It is not authoritative for task states and transitions ([`../SPEC.md`](../SPEC.md)), persistence architecture ([`../ARCHITECTURE.md`](../ARCHITECTURE.md)), product scope ([`../PRD.md`](../PRD.md)), security ([`SECURITY.md`](SECURITY.md)), or verified repository state ([`../PROJECT_CONTEXT.md`](../PROJECT_CONTEXT.md)).

**Consistency obligations.** This document must not contradict `SPEC.md` on lifecycle semantics (states, allowed transitions, terminal states, explicit retries, never silently reopening a terminal task) or `ARCHITECTURE.md` on persistence strategy (PostgreSQL as durable source of truth, transactions for task creation and lifecycle changes, no task loss between commit and dispatch, migrations, connection pooling, indexes justified by measured query patterns, bounded query timeouts). Provisional values are marked **Proposed**; owner choices are marked **Unresolved decision**.

## 2. Data ownership and source-of-truth rules

### 2.1 Durable ownership

PostgreSQL is the durable source of truth for task identity, owner, current state and timestamps (`tasks`); lifecycle history (`task_transitions`); execution attempts, leases and outcomes (`task_attempts`); per-step durable results (`task_steps`); approval requests and decisions (`approvals`); security- and lifecycle-relevant events (`audit_events`); the ordered client-visible **event log used for SSE replay** (`task_events`); and dispatch intent (`outbox`). Artifact metadata and content references (`artifacts`) are **Proposed**.

### 2.2 Redis is never the record of truth

Redis may hold **ephemeral coordination only**: rate-limit counters, bounded-TTL caches of derived read models, deduplication keys, or a dispatcher wake-up hint. Rules:

- Never the only copy of durable task state, transitions, attempts, approvals, audit events, or dispatch intent.
- A Redis flush, eviction, restart, or failover must be survivable by rebuilding every value from PostgreSQL within bounded time.
- Correctness must never depend on a cache hit.

### 2.3 Every derived copy must name its invalidation trigger

| Derived copy | Location | Invalidation trigger |
|---|---|---|
| Task snapshot read model (Proposed) | Redis or materialized view | Written in the same transaction as its `tasks` row, or invalidated on `tasks.version` change |
| Task list page cache (Proposed) | Redis | Invalidated on any `tasks` change for that owner; bounded TTL is a backstop only |
| Dispatcher wake-up signal (Proposed) | Redis channel | Never invalidated — a hint only; the dispatcher always re-queries `outbox` |
| SSE event buffer (Proposed) | In-process | Never invalidated — never authoritative; clients recover by fetching the task snapshot |
| Generated TypeScript contract types | Build artifact | Regenerated on contract change; never hand-edited |

### 2.4 Non-negotiable rules

- **SSE connections and in-memory state are never the record of truth.** A stream delivers already-persisted events; important transitions are persisted independently of a transient connection.
- **Task acceptance is a database commit.** No success response if durable acceptance or dispatch intent failed (`SPEC.md`).
- **Every state change writes its history row in the same transaction.** No code path updates state without the matching `task_transitions` row.
- **The database is a backstop, not the authority** (§4).

## 3. Entity model

The designs below are **Proposed** except where migration 0003 implements them (see Core tables below). Keys follow ADR 0008: internal `bigint` identity primary and foreign keys; a UUIDv7 `public_id` wherever an identifier leaves the server.

### 3.1 `tasks` — identity and current lifecycle position

**Purpose:** one row per task; authoritative current state and anchor for all history. Optimized for point reads and owner-scoped list views.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key, `GENERATED ALWAYS AS IDENTITY`. **Internal only — never exposed.** Owner-approved 2026-10-13 (`docs/decisions/0008`) |
| `public_id` | `uuid` | no | **UUIDv7.** UNIQUE. The only identifier exposed in API responses, event payloads, and URLs. A test must assert `id` never appears in a response body |
| `workspace_id` | `bigint` | no | FK → `workspaces.id`. **The isolation boundary** — owner-approved 2026-10-13 (`docs/decisions/0003`). Every query is scoped by it; a client never supplies it |
| `owner_id` | `bigint` | no | FK → `users.id`. The user who submitted the task |
| `title` | `text` | yes | Bounded length (**Proposed**). Optional; may be derived from the prompt |
| `description` | `text` | yes | User-facing description, not the full agent payload |
| `request_payload_ref` | `text` | yes | Reference to the stored request; **Unresolved decision:** inline `jsonb` vs object storage |
| `request_digest` | `text` | yes | Digest of the normalized request; supports idempotent submission |
| `state` | `text` | no | CHECK against the seven states in `SPEC.md` |
| `terminal_reason` | `text` | yes | Machine-readable reason code. **Required (non-null) exactly when `state` is terminal.** See the code set below |
| `state_changed_at` | `timestamptz` | no | When `state` last changed |
| `created_at` | `timestamptz` | no | Default `now()` |
| `updated_at` | `timestamptz` | no | Maintained by application or trigger |
| `started_at` | `timestamptz` | yes | First transition into `running` |
| `finished_at` | `timestamptz` | yes | Set exactly once on entering a terminal state |
| `attempt_count` | `integer` | no | Default `0`; monotonic; never decremented |
| `current_attempt_id` | `bigint` | yes | FK → `task_attempts.id`, added after both tables exist (cycle) |
| `version` | `bigint` | no | Default `0`; optimistic-locking token, incremented on every write |
| `cancel_requested_at` | `timestamptz` | yes | Cancellation **requested**, not confirmed |
| `cancel_requested_by` | `bigint` | yes | FK → `users.id` |
| `retry_of` | `bigint` | yes | FK → `tasks.id`, `ON DELETE SET NULL`; the failed task this one retries |
| `stage` | `text` | yes | `planning`, `executing` or `verifying`; advisory, written by the worker while `running`, shown only then (migration `0010`) |
| `is_terminal` | `boolean` | no | Default `false`; denormalized for fast non-terminal filtering |
| `correlation_id` | `text` | yes | `X-Request-ID` of the submission; the worker logs it. Client-chosen, so never used for a decision |
| `last_error_code` | `text` | yes | Stable machine-readable code; no stack traces or secrets |
| `check_script` | `text` | yes | The submitter's Python check, at most 16 KiB (migration `0018`) |
| `check_output` | `text` | yes | What the check printed, at most 2000 characters; cleared by `prune` with the other outputs (migration `0018`) |

#### `terminal_reason` code set

**Owner-approved 2026-10-13** (`docs/decisions/0010-approval-outcome-transitions.md`). Invariant: `state IN ('completed','failed','cancelled')` ⟺ `terminal_reason IS NOT NULL AND finished_at IS NOT NULL`.

| Code | Terminal state | Meaning |
|---|---|---|
| `completed_verified` | `completed` | Verification passed |
| `completed_partial` | `completed` | Nothing verified it: no check was run, or (tasks before 2026-12-21) none existed |
| `approval_rejected` | `failed` | An authorized human declined the gated action |
| `approval_expired` | `failed` | The decision window closed with no decision. **Permits no action** |
| `verification_failed` | `failed` | The submitter's check ran and did not exit 0 |
| `retries_exhausted` | `failed` | Bounded retries exhausted |
| `budget_exhausted` | `failed` | Step, time, token, or cost ceiling reached |
| `policy_denied` | `failed` | A tool or action was denied by policy and the task could not continue |
| `internal_error` | `failed` | Unrecoverable internal failure |
| `cancelled_by_request` | `cancelled` | Cancellation requested by an authorized principal took effect: confirmed by the worker, or at once when no worker held the task (ADR 0015) |

Enforce with a `CHECK` constraint over the allowed code set, and a paired constraint that a terminal `state` requires a non-null `terminal_reason`. Expiry and rejection use **distinct** codes so that timeout is observable as its own outcome rather than hidden inside a generic failure.

**Relationships:** belongs to a user (and tenant, Proposed); has many attempts, transitions, steps, approvals, audit events, outbox rows, and artifacts (Proposed).

**Invariants:** `is_terminal` ⟺ `state IN ('completed','failed','cancelled')`, and `finished_at` is set once and never cleared. `cancel_requested_at` is independent of `state`: an accepted request while `running` does not change state until the worker confirms it (`SPEC.md`). Retry is explicit: a user retry of a `failed` task inserts a new task whose `retry_of` names it (owner decision, 2026-12-19); a terminal task is never reopened.

### 3.2 `task_transitions` — append-only lifecycle history

**Purpose:** the replayable, append-only record of every actual state change, making "state survives restart" auditable rather than asserted.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `task_id` | `bigint` | no | FK → `tasks.id`, `ON DELETE CASCADE` |
| `attempt_id` | `bigint` | yes | FK → `task_attempts.id`; null when not attempt-scoped |
| `from_state` | `text` | yes | Null only for the initial creation row (`NULL → queued`) |
| `to_state` | `text` | no | CHECK against the seven states |
| `actor_type` | `text` | no | CHECK in (`user`,`system`,`worker`) |
| `actor_id` | `bigint` | yes | FK → `users.id` for `user`; worker identity otherwise |
| `actor_label` | `text` | yes | Display-only description of the actor |
| `reason` | `text` | yes | Required by policy for cancellation, block, failure, approval-gated transitions |
| `occurred_at` | `timestamptz` | no | Default `now()`; logical transition time |
| `correlation_id` | `text` | yes | Joins the transition to its request/worker trace |
| `metadata` | `jsonb` | yes | Small redaction-aware context; no secrets |

**Append-only:** no `UPDATE`, no `DELETE` except by the retention job or `tasks` cascade (§9). Enforced by trigger (§4.3).

**Invalid-transition rejections — decision: do not persist them here. Record them in `audit_events`** (`action = 'transition.rejected'`, with task, from/to states, actor, reason, correlation ID) plus a structured log line and a counter metric. Rationale: (1) this table must stay a faithful replayable history of *actual* changes, or every consumer must filter; (2) a rejected transition is not a lifecycle event — `SPEC.md` rejects and tests invalid transitions; (3) persisting rejections in an append-only table creates unbounded write amplification, letting a buggy or hostile caller degrade every later read of the task. Counter-argument acknowledged: probing attempts are then visible only in `audit_events` and metrics, which is where other security-relevant rejections already live and where rate limiting applies. **Proposed.**

### 3.3 `task_attempts` — explicit retry and lease history

**Purpose:** one row per deliberate execution attempt, carrying the lease identity that makes a claim recoverable after a crash.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `task_id` | `bigint` | no | FK → `tasks.id` |
| `attempt_number` | `integer` | no | 1-based; unique per task |
| `started_at` | `timestamptz` | no | Default `now()` |
| `ended_at` | `timestamptz` | yes | Null while in flight |
| `outcome` | `text` | yes | CHECK in (`succeeded`,`failed`,`cancelled`,`abandoned`), **Proposed**; null while in flight |
| `error_class` | `text` | yes | **Proposed** taxonomy: `transient`,`permanent`,`policy`,`timeout`,`budget`,`cancelled` |
| `error_code` | `text` | yes | Stable machine-readable code |
| `worker_id` | `text` | yes | Worker/lease identity holding the attempt |
| `checkpoint_ref` | `text` | yes | Workflow checkpoint reference; checkpointing supports workflow recovery but does not guarantee queue delivery (`SPEC.md`) |
| `created_at` | `timestamptz` | no | Default `now()` |

**Constraints:** `UNIQUE (task_id, attempt_number)`; at most one in-flight attempt per task via a partial unique index on `(task_id) WHERE ended_at IS NULL` (**Proposed**, §6).

### 3.4 `task_steps` — durable per-stage results for idempotent resume

**Purpose:** make redelivered or resumed work idempotent at the stage boundary — a step whose idempotency key already succeeded is not re-executed.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `task_id` | `bigint` | no | FK → `tasks.id`; denormalized so step lookup need not join attempts |
| `attempt_id` | `bigint` | no | FK → `task_attempts.id` |
| `step_key` | `text` | no | Stable stage identity, e.g. `plan`/`execute`/`verify`/`report` — **Proposed** naming |
| `idempotency_key` | `text` | no | Unique; derived from task, step, and inputs digest |
| `status` | `text` | no | CHECK in (`pending`,`running`,`succeeded`,`failed`,`skipped`) |
| `inputs_digest` | `text` | no | Changed digest yields a new idempotency key |
| `outputs_ref` | `text` | yes | Reference to stored outputs; large outputs are never inline |
| `outputs_summary` | `jsonb` | yes | Small redaction-aware summary safe to return to clients |
| `started_at` | `timestamptz` | yes | |
| `finished_at` | `timestamptz` | yes | |
| `duration_ms` | `integer` | yes | Measured server-side duration |
| `error_code` | `text` | yes | |
| `created_at` | `timestamptz` | no | |

**Constraints:** `UNIQUE (idempotency_key)`; `UNIQUE (attempt_id, step_key)` (**Proposed**).

### 3.5 `approvals` — human decision records

**Purpose:** record that a task paused for a human decision, and what that decision was, with the invariant that only a human-authorized actor may decide.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `task_id` | `bigint` | no | FK → `tasks.id` |
| `attempt_id` | `bigint` | yes | FK → `task_attempts.id`; the attempt that paused |
| `requested_action` | `text` | no | The consequential action awaiting approval |
| `requested_scope` | `jsonb` | no | Bounded, validated description of exactly what is approved |
| `requested_by_type` | `text` | no | CHECK in (`user`,`system`,`worker`) |
| `requested_by` | `bigint` | yes | FK → `users.id` when a user requested it |
| `requested_at` | `timestamptz` | no | Default `now()` |
| `expires_at` | `timestamptz` | yes | An expired request cannot be approved |
| `decision` | `text` | yes | CHECK in (`approved`,`rejected`,`superseded`); null while pending |
| `decided_by` | `bigint` | yes | FK → `users.id`; **must** be a human-authorized user |
| `decided_at` | `timestamptz` | yes | |
| `decision_reason` | `text` | yes | Human-supplied reason; the machine-readable outcome code lives on the task/transition (`approval_rejected`, `approval_expired`) |
| `expired_at` | `timestamptz` | yes | Set when the request expires with no decision; a **system** outcome, never a human one |
| `correlation_id` | `text` | yes | |

**Invariants:** `decision IS NULL` ⟺ `decided_by IS NULL AND decided_at IS NULL`; `expired_at IS NOT NULL` ⟹ `decision IS NULL`. Authorization cannot be expressed as a CHECK, so "only a human-authorized actor may decide" is enforced in domain logic and reinforced by a trigger rejecting `decided_by` values outside the authorized set (**Proposed**) — a service account or worker must never decide. A decision is accepted only when the task is actually in `needs_approval` for that scope (`SPEC.md`, [`TESTING.md`](TESTING.md)). Decisions are immutable; a reversal is a new approval request.

**Approval outcomes and task state.** Per [`decisions/0010`](decisions/0010-approval-outcome-transitions.md) (Accepted), rejection and expiry both move the task `needs_approval → failed`, with `terminal_reason` `approval_rejected` or `approval_expired`. `approvals` stores the decision, decider, expiry and reason; the task change and its `task_transitions` row are written in the same transaction. The worker expires overdue approvals with a periodic query (ADR 0015). Approval records are retained independently of the task outcome (subject to §9).

### 3.6 `audit_events` — security- and lifecycle-relevant trail

**Purpose:** one append-only stream for policy decisions, tool invocations, approvals, cancellation requests, rejected transitions, and other security-relevant actions, correlated across API, worker, and tools.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `occurred_at` | `timestamptz` | no | Default `now()` |
| `actor_type` | `text` | no | CHECK in (`user`,`system`,`worker`,`tool`) |
| `actor_id` | `bigint` | yes | FK → `users.id` where applicable |
| `action` | `text` | no | Stable name, e.g. `task.created`, `transition.rejected`, `tool.invoked`, `approval.decided` |
| `target_type` | `text` | no | e.g. `task`, `approval`, `tool_invocation` |
| `target_id` | `bigint` | yes | Not an FK: targets vary by type |
| `task_id` | `bigint` | yes | FK → `tasks.id`; denormalized for task-scoped audit reads |
| `correlation_id` | `text` | yes | Primary trace join key |
| `outcome` | `text` | no | CHECK in (`success`,`denied`,`error`) |
| `payload` | `jsonb` | yes | Redaction-aware structured detail |
| `payload_redacted` | `boolean` | no | Default `true`; documents that no raw sensitive content was stored |

**Raw sensitive content must not be stored by default** (`SECURITY.md`): no prompts, repository contents, tool output, tokens, or credentials in `payload` — store identifiers, digests, sizes, and bounded summaries. Storing raw content requires an explicit owner-approved justification (**Unresolved decision**). **Append-only:** no `UPDATE`/`DELETE` except by the documented retention/erasure procedure (§9); enforced by trigger (§4.3).

### 3.7 `task_events` — durable, ordered progress and lifecycle event log

**Purpose:** persist the ordered per-task event stream that the SSE endpoint replays. Without this table, `GET /api/v1/tasks/{task_id}/events` cannot honour `Last-Event-ID` reconnect or "recover the current task state after reconnect" (`PRD.md` PR-006), and `ARCHITECTURE.md`'s rule that important transitions are persisted independently of a transient connection cannot be satisfied. This table is the durable record; the SSE connection is only a delivery mechanism (`docs/API_CONTRACTS.md` §7).

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key |
| `task_id` | `bigint` | no | FK → `tasks.id`, `ON DELETE CASCADE` |
| `seq` | `bigint` | no | **Per-task, strictly increasing, gapless from 1.** UNIQUE (`task_id`, `seq`). This is the SSE `id:` value and the `Last-Event-ID` replay cursor |
| `event_type` | `text` | no | The event name from `docs/API_CONTRACTS.md` §7.3 (for example `task.status_changed`, `approval.requested`, `stage.progress`) |
| `schema_version` | `smallint` | no | Default `1`; lets the payload contract evolve without breaking replay of old rows |
| `occurred_at` | `timestamptz` | no | Default `now()`; the client-visible timestamp |
| `attempt` | `integer` | yes | FK → `task_attempts.attempt_number` semantics; null for task-level events |
| `stage` | `text` | yes | Graph stage that emitted it (`plan`/`execute`/`verify`/`report`), where applicable |
| `actor` | `text` | no | Who caused it: principal id, `worker`, or `system` |
| `from_state` | `text` | yes | Set for lifecycle events |
| `to_state` | `text` | yes | Set for lifecycle events |
| `reason` | `text` | yes | Bounded, machine-readable reason code |
| `correlation_id` | `text` | yes | Joins this event to `audit_events` |
| `payload` | `jsonb` | yes | Bounded and **redaction-aware**: no prompts, repository contents, tool output, tokens, or credentials (`SECURITY.md`). Enforce a maximum serialized size; exceeding it must fail the write rather than truncate silently |

**Invariants and rules:**

- **Append-only.** No `UPDATE`/`DELETE` except by the documented retention/erasure procedure (§9); enforced by trigger (§4.3).
- **`seq` is allocated per task inside the same transaction as the state change it describes.** A state transition and its `task.status_changed` event commit together, so the log can never disagree with `tasks.state`. Do not allocate `seq` from a global sequence: replay and `Last-Event-ID` are task-scoped, and a global sequence would leak cross-tenant event volume through the ordering gap.
- **Accepted (ADR 0015):** only durable events take a `seq`; progress updates are sent without one, are not stored, and may be dropped.
- **Gaps are a defect, not a compression opportunity.** A client reconnecting with a stale `Last-Event-ID` must be able to determine whether its view is complete. The `docs/API_CONTRACTS.md` §7.6 `snapshot_required` path is what covers a genuinely unrecoverable case.
- **This is not the audit trail.** `audit_events` (§3.6) records security-relevant decisions; `task_events` records client-visible progress. They overlap deliberately for lifecycle changes and are correlated by `correlation_id`, but they have different retention and different access rules (see §9).
- **Do not use this table as a work queue.** Dispatch intent lives in `outbox` (§3.8).

**Retention note:** this is the most write-heavy table in the schema — one or more rows per stage. See §9 for its distinct, shorter retention window and the coalescing guidance in `docs/API_CONTRACTS.md` §7.8.

### 3.8 `outbox` — transactional outbox for dispatch

**Purpose:** hold **dispatch intent** so a task cannot be lost between the database commit and queue dispatch.

**Why it exists.** The naive sequence commits the task and then enqueues the job. If the process crashes, the connection drops, or the broker rejects the message in between, the task is durably accepted — the client already received `202 Accepted` — but no worker will ever run it, and it is silently stranded. `ARCHITECTURE.md` requires dispatch design that avoids exactly this.

**How it closes the window.** The intent row is written **in the same transaction** as the `tasks` row, so the transaction commits both or neither. A separate dispatcher reads unclaimed rows and delivers them. A crash at any point after commit is therefore recoverable, because the intent is durable. Delivery becomes **at-least-once**, which `ARCHITECTURE.md` anticipates; idempotency comes from `task_steps.idempotency_key` and attempt/lease bookkeeping.

| Column | Type | Null | Constraints / notes |
|---|---|---|---|
| `id` | `bigint` | no | Primary key; the deduplication handle |
| `task_id` | `bigint` | no | FK → `tasks.id` |
| `intent_type` | `text` | no | CHECK in (`dispatch`,`cancel`,`resume`) — **Proposed** value set |
| `status` | `text` | no | CHECK in (`pending`,`claimed`,`delivered`,`dead_letter`) |
| `created_at` | `timestamptz` | no | Default `now()`; set in the task-creation transaction |
| `next_attempt_at` | `timestamptz` | no | Default `now()`; backoff schedule |
| `attempt_count` | `smallint` | no | Default `0`; incremented on each claim |
| `max_attempts` | `smallint` | no | Default **Proposed**; exhaustion moves the row to `dead_letter` |
| `claimed_at` | `timestamptz` | yes | |
| `lease_owner` | `text` | yes | Worker/dispatcher identity holding the claim |
| `lease_expires_at` | `timestamptz` | yes | Crash recovery: an expired lease makes the row claimable again |
| `delivered_at` | `timestamptz` | yes | |
| `dead_lettered_at` | `timestamptz` | yes | Set exactly once |
| `last_error_code` | `text` | yes | No stack traces or secrets |
| `payload_hint` | `jsonb` | yes | Small routing hint only; the task row stays authoritative |

**Invariants:** `status = 'claimed'` ⟹ `lease_owner IS NOT NULL AND lease_expires_at IS NOT NULL`; `status = 'dead_letter'` ⟹ `dead_lettered_at IS NOT NULL`. Dead-letter rows are **not** retried automatically: re-drive is a deliberate, audited operation that inserts a **new** outbox row and creates a new explicit attempt — consistent with `SPEC.md`'s rule that retries are explicit and terminal tasks are never silently reopened.

**Event cap (2026-12-19).** Migration `0009` refuses a task event numbered above 1000, except status changes and terminal events, so a capped task can still finish. Today's lifecycle events stay far below it.

**Wake-up (2026-12-19).** Migration `0008` sends `NOTIFY outbox` when rows are inserted; an idle worker listens and claims at once. The notification is only a hint and carries no data (`decisions/0002`): the worker still polls every 2 s, which covers a lost notification, a retry falling due and an expired lease.

**Reconciliation with [`decisions/0002`](decisions/0002-durable-job-dispatch.md).** That record (Accepted) chooses this transactional outbox with the statuses `pending`, `claimed`, `delivered` and `dead_letter`. `claimed` means a lease is held and `delivered` means the intent is finished, so expired leases can be reclaimed. The worker may poll `outbox` directly; Redis and `LISTEN`/`NOTIFY` are optional accelerators only (§2.2).

### Agent checkpoint tables (implemented)

`checkpoints`, `checkpoint_blobs`, `checkpoint_writes` and `checkpoint_migrations` hold the LangGraph agent's paused and completed state. Their definition is [`../backend/migrations/0002_langgraph_checkpoints.sql`](../backend/migrations/0002_langgraph_checkpoints.sql) and their ownership rules are in [ADR 0014](decisions/0014-agent-checkpoint-storage.md). 

### Core tables (implemented)

[`../backend/migrations/0003_core_tasks.sql`](../backend/migrations/0003_core_tasks.sql) creates `users`, `workspaces`, `workspace_members`, `tasks`, `task_attempts`, `task_transitions`, `task_steps`, `approvals`, `audit_events`, `task_events` and `outbox`. Task submission, reads, cancel and approval use them, and so does the worker in `agent/devflow_agent/worker.py` (ADR 0013 amendment of 2026-12-19). Where the migration differs from the sketches in this section, the migration is what exists:

- `public_id` has no database default, because PostgreSQL 17 cannot generate UUIDv7; the application supplies it.
- Deleting a task cascades to its rows. `audit_events.task_id` is not a foreign key, so the audit fact survives.
- History tables refuse `UPDATE`. They do not refuse `DELETE`, which waits for a least-privilege database role; anonymising an audit row will need the trigger lifted by that procedure.
- Migration `0004_auth.sql` adds `sessions`, `idempotency_keys` and sign-in columns on `users`. The personal data is `users.username` (to sign in) and `display_name` (to show who acted); passwords and session tokens are stored only as hashes.
- Idempotency keys live as long as their task.
- Migration `0005_decisions.sql` adds `approvals.public_id` (external form `appr_<hex>`) and the decision value `superseded`, set when a paused task is cancelled. A cancelled task's open outbox rows are deleted, because `dead_letter` means a failure needing recovery. Cancel and approval lock the task row before writing its events, and the worker does the same.
- Migration `0006_access_tokens.sql` adds `personal_access_tokens`: a SHA-256 `token_hash`, `scope` `read` or `write`, and `expires_at` after `created_at` and at most 90 days later (CHECK constraints). Revocation sets `revoked_at`; rows are not deleted.
- Artifacts and tool invocations have no tables.
- Migration `0015_workspace_files.sql` adds `workspace_files` (workspace, uploader, name, size, digest) and `file_chunks` (whole lines up to about 2,000 characters, with a `simple` `tsvector` and a GIN index). The worker searches them, scoped by the task row's `workspace_id`. `prune` never deletes them by age (owner decision, 2026-12-21).
- Migration `0016_erased_sandboxes.sql` adds `erased_sandboxes`: the ids of erased tasks, so the worker can remove their containers. It holds no content; a row goes once the container is removed, or after two days.
- Migration `0017_database_roles.sql` creates the roles `devflow_api` and `devflow_worker` and grants each the table rights its process uses. Neither can change the schema or update or delete `audit_events`, and the worker cannot read users, sessions or tokens. A table added by a later migration must be granted there.

### 3.9 Proposed tables conditioned on unresolved decisions

| Table | Purpose | Key columns (sketch) | Blocking decision |
|---|---|---|---|
| `tenants` | Superseded: the `workspaces` table is the boundary (ADR 0003) | `id`, `slug`, `name`, `created_at` | None; row-level security is open (§12) |
| `tool_invocations` | Per-tool-call governance record: allowlist decision, duration, output size, outcome | `id`, `task_id`, `attempt_id`, `step_id`, `tool_name`, `args_digest`, `decision`, `started_at`, `finished_at`, `output_bytes`, `outcome`, `correlation_id` | Tool-gateway contract; whether this folds into `audit_events` |
| `artifacts` | Result payloads, diffs, test evidence, and their storage references | `id`, `task_id`, `step_id`, `kind`, `content_ref`, `content_digest`, `bytes`, `media_type`, `created_at`, `expires_at` | Whether large outputs live in PostgreSQL, object storage, or both |

`tool_invocations` and `artifacts` are **Proposed** and must not be implemented before the corresponding owner decision. `users` exists (migrations `0003` and `0004`).

**Tables required by accepted decisions:** `users`, `sessions`, `workspaces`, `workspace_members` (roles `owner`, `member`, `viewer`; ADR 0015, ADR 0016), `idempotency_keys` and `personal_access_tokens` exist (see Core tables above).

### 3.10 Entity relationship diagram

Entity names are the exact table names above. The attribute lists on the core entities are **key columns only**; every column is specified in the tables above, and columns for the **Proposed** entities appear in §3.9.

**Accepted tenancy change (2026-10-13):** `tenants` is replaced by **`workspaces`** as the isolation boundary, with an owning user. A workspace membership table and its roles are **required before workspace access control is implemented** and are decided in [`decisions/0015`](decisions/0015-roles-cancellation-expiry-events.md): `owner`, `member`, `viewer`.

```mermaid
erDiagram
    workspaces ||--o{ workspace_members : "has"
    users ||--o{ workspace_members : "belongs to"
    workspaces ||--o{ tasks : "isolates"
    users ||--o{ tasks : "submits"
    users ||--o{ approvals : "requests"
    users ||--o{ approvals : "decides"
    tasks ||--o{ task_attempts : "runs"
    tasks ||--o{ task_transitions : "records"
    tasks ||--o{ task_steps : "has"
    tasks ||--o{ approvals : "requires"
    tasks ||--o{ audit_events : "audits"
    tasks ||--o{ task_events : "streams"
    tasks ||--o{ outbox : "dispatches"
    task_attempts ||--o{ task_transitions : "attributes"
    task_attempts ||--o{ task_steps : "executes"
    task_attempts ||--o{ approvals : "gates"
    task_attempts ||--o{ tool_invocations : "invokes"
    task_steps ||--o{ tool_invocations : "records"
    tasks ||--o{ artifacts : "produces"
    task_steps ||--o{ artifacts : "produces"

    workspaces {
        bigint id PK
        uuid public_id
        bigint owner_id FK
        text name
        timestamptz created_at
    }

    workspace_members {
        bigint workspace_id FK
        bigint user_id FK
        text role
        timestamptz joined_at
    }

    task_events {
        bigint id PK
        bigint task_id FK
        bigint seq
        text event_type
        smallint schema_version
        timestamptz occurred_at
        integer attempt
        text stage
        text actor
        text from_state
        text to_state
        text reason
        text correlation_id
        jsonb payload
    }

    tasks {
        bigint id PK
        uuid public_id
        bigint workspace_id FK
        bigint owner_id FK
        text state
        text terminal_reason
        timestamptz updated_at
        timestamptz started_at
        timestamptz finished_at
        integer attempt_count
        bigint current_attempt_id FK
        bigint version
        timestamptz cancel_requested_at
        bigint retry_of FK
        boolean is_terminal
    }

    task_transitions {
        bigint id PK
        bigint task_id FK
        bigint attempt_id FK
        text from_state
        text to_state
        text actor_type
        bigint actor_id FK
        text reason
        timestamptz occurred_at
        text correlation_id
    }

    task_attempts {
        bigint id PK
        bigint task_id FK
        integer attempt_number
        timestamptz started_at
        timestamptz ended_at
        text outcome
        text error_class
        text worker_id
        text checkpoint_ref
    }

    task_steps {
        bigint id PK
        bigint task_id FK
        bigint attempt_id FK
        text step_key
        text idempotency_key
        text status
        text inputs_digest
        text outputs_ref
        integer duration_ms
        text error_code
    }

    approvals {
        bigint id PK
        bigint task_id FK
        bigint attempt_id FK
        text requested_action
        jsonb requested_scope
        timestamptz requested_at
        timestamptz expires_at
        text decision
        bigint decided_by FK
        timestamptz decided_at
    }

    audit_events {
        bigint id PK
        timestamptz occurred_at
        text actor_type
        bigint actor_id FK
        text action
        text target_type
        bigint target_id
        bigint task_id FK
        text correlation_id
        text outcome
    }

    outbox {
        bigint id PK
        bigint task_id FK
        text intent_type
        text status
        timestamptz created_at
        timestamptz next_attempt_at
        smallint attempt_count
        smallint max_attempts
        timestamptz claimed_at
        text lease_owner
        timestamptz lease_expires_at
        timestamptz delivered_at
        timestamptz dead_lettered_at
    }
```

`tasks.current_attempt_id` participates in a cycle with `task_attempts.task_id`; that constraint must be added after both tables exist (**Proposed**).

## 4. Lifecycle enforcement in the database

**Authoritative transition validation lives in domain logic**, as `SPEC.md` requires (enforced centrally, not only in the UI) and `ARCHITECTURE.md` repeats. The database is **defense in depth**: it makes corruption harder and louder and cannot be bypassed by a buggy code path, but it does not become the state machine.

### 4.1 What the database can and cannot enforce

| Concern | Enforceable in the database | Notes |
|---|---|---|
| State is one of the seven allowed values | Yes — CHECK constraint | §4.2 |
| `actor_type` is `user`/`system`/`worker` | Yes — CHECK constraint | |
| A transition references a real task and attempt | Yes — foreign keys | |
| Transition and audit rows are append-only | Yes — trigger | §4.3 |
| Two writers cannot transition from the same version | Yes — optimistic compare-and-swap | §4.4 |
| The (`from_state`,`to_state`) pair is allowed | Partially — a CHECK could encode the matrix | Recommended **against** for MVP; §4.2 |
| The actor is *authorized* for this transition | No | Domain logic + API authorization |
| A human made the approval decision | Partially — trigger restricting `decided_by` | §3.5 |
| Approval accepted only when truly in `needs_approval` | No | Domain logic, same transaction |
| Retry limits, deadlines, budget policy | No | Domain logic and worker policy |
| A terminal task is not silently reopened | Partially — `is_terminal`/`finished_at` invariant + trigger rejecting terminal→non-terminal | §4.3 |

### 4.2 Enumerating states: enum type vs lookup table vs CHECK

| Option | Advantage | Cost |
|---|---|---|
| PostgreSQL `ENUM` type | DB-native typing, compact storage | Adding a value is a schema type change; ordering semantics invite misuse; renaming/removing is painful; expand/contract becomes awkward |
| Lookup table + FK | Referential integrity; can carry metadata (label, terminality, order); values added by data migration | Extra join on hot paths unless cached; the table must be seeded before the constraint is valid; the domain enum can drift from the table |
| `text` column + `CHECK` | Simple, explicit, portable, trivially reviewable in a migration diff | The allowed list is duplicated in migration SQL and must be replaced (drop/add) to change |

**Recommendation (Proposed):** use a `text` column with an explicit **CHECK** constraint listing the seven states, **generated from the domain enum** so migration and code cannot drift, and add a read-only `task_states` lookup table only if the UI or policy layer needs per-state metadata or the owner requires joinable integrity. Do **not** encode the full transition matrix as a CHECK in MVP: it duplicates the domain rule in a second, harder-to-read place, muddies which layer the "invalid transitions are unit-tested" requirement covers, and forces a constraint rewrite for every lifecycle change. If the owner later wants database-level transition enforcement, a `task_state_transitions(from_state, to_state)` lookup table with a composite FK from `task_transitions` is more maintainable. **Unresolved decision:** the owner may prefer stricter database enforcement.

### 4.3 Append-only enforcement (trigger sketch)

**Illustrative DDL sketch — not a migration, not applied anywhere.**

```sql
-- Sketch only. Identifiers and function bodies are illustrative.
CREATE OR REPLACE FUNCTION reject_history_mutation()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
    RAISE EXCEPTION 'append-only table: % cannot be modified', TG_TABLE_NAME
        USING ERRCODE = 'restrict_violation';
END;
$$;

CREATE TRIGGER task_transitions_append_only
    BEFORE UPDATE OR DELETE ON task_transitions
    FOR EACH ROW EXECUTE FUNCTION reject_history_mutation();
```

The same trigger applies to `audit_events` (**Proposed**). **Trade-off:** a blanket trigger must be lifted deliberately, by an owner-approved audited procedure, for the retention/erasure job (§9) and because `ON DELETE CASCADE` from `tasks` fires row triggers. **Proposed:** permit deletes only for a dedicated retention role and route user erasure through that procedure.

A `BEFORE UPDATE` trigger on `tasks` should additionally reject a write that leaves a terminal state or clears `finished_at` once set — the backstop for "never silently reopen a terminal task". It must not judge whether a retry is legitimate; the legitimate path is a new attempt or a new task created by domain logic.

### 4.4 Optimistic concurrency for transitions

**Illustrative statement sketch — not a migration, not applied anywhere.**

```sql
-- Sketch: the transition applies only if the observed version is unchanged.
UPDATE tasks
   SET state            = $3,
       version          = version + 1,
       state_changed_at = now(),
       updated_at       = now(),
       is_terminal      = ($3 IN ('completed','failed','cancelled')),
       finished_at      = CASE WHEN $3 IN ('completed','failed','cancelled')
                               THEN COALESCE(finished_at, now()) ELSE finished_at END
 WHERE id = $1 AND version = $2 AND state = $4;
-- Zero rows affected means a concurrent writer won: re-read and re-validate.
```

The `state = $4` predicate stops a stale reader applying a transition computed from an outdated `from_state`. History and audit inserts share the transaction (§5). A zero-row result is not an error to hide: reload, re-validate against the domain state machine, then retry or return a conflict.

## 5. Transaction boundaries

### 5.1 Operations that must be a single transaction

| Operation | Statements in the transaction | Why one transaction |
|---|---|---|
| Task creation | `INSERT tasks` (`queued`) + `INSERT task_transitions` (`NULL → queued`) + `INSERT audit_events` (`task.created`) + `INSERT outbox` (dispatch intent) | A committed task without dispatch intent is a stranded task that already returned `202`; this closes the commit-then-enqueue window (§3.7) |
| Lifecycle change | `UPDATE tasks ... WHERE id AND version` + `INSERT task_transitions` + `INSERT task_events` (`task.status_changed`, allocating `seq`) + `INSERT audit_events` when security-relevant | History must never disagree with current state; a state change without its history row is unauditable and unrecoverable, and a state change without its event row makes SSE replay lie |
| Approval decision | `UPDATE approvals` (guarded on `decision IS NULL` and `expires_at`) + `UPDATE tasks` out of `needs_approval` + `INSERT task_transitions` + `INSERT task_events` + `INSERT audit_events` + `INSERT outbox` (`resume`) | A decision that does not resume, or a resume with no recorded decision, violates `SPEC.md` and `SECURITY.md` |
| Worker lease claim | `SELECT ... FOR UPDATE SKIP LOCKED` + `UPDATE outbox` (claim/lease) + `UPDATE tasks` (`queued → running`, version check) + `INSERT task_attempts` + `INSERT task_transitions` + `INSERT task_events` + `INSERT audit_events` | A crash must not leave a `running` task with no attempt or an attempt with no state change |
| Cancellation request (`running`) | `UPDATE tasks SET cancel_requested_at, cancel_requested_by, version` + `INSERT task_events` + `INSERT audit_events` | Records the *request* without changing state, per `SPEC.md`; the worker confirms |
| Cancellation with no worker (`queued`, `blocked`, `needs_approval`) (ADR 0015) | `UPDATE tasks` (`cancelled`) + `INSERT task_transitions` + `INSERT task_events` + `INSERT audit_events` + close any pending outbox row or approval | No worker holds the task, so nothing else would ever confirm it |
| Approval expiry (ADR 0015: the worker's sweep) | `UPDATE approvals SET expired_at` + `UPDATE tasks` (`failed`, `approval_expired`) + `INSERT task_transitions` + `INSERT task_events` + `INSERT audit_events` | Something must own expiry; expiry never authorizes the action |
| Progress event | None: not stored (ADR 0015) | Progress is advisory and may be dropped; it never bumps `tasks.version` |
| Step completion | `INSERT task_steps ... ON CONFLICT (idempotency_key) DO NOTHING` + `INSERT task_events` + audit where required | The idempotency key must be durably claimed exactly once before its side effect counts as done |
| Attempt completion | `UPDATE task_attempts` (outcome) + `UPDATE tasks` (terminal) + `INSERT task_transitions` + final `task_steps` + `INSERT task_events` + `INSERT audit_events` + `UPDATE outbox SET status='delivered'` | A half-applied completion leaves a task stuck in `running` forever |

### 5.2 Isolation level

**Proposed: `READ COMMITTED` (PostgreSQL default) for all application transactions, with explicit row locking or compare-and-swap wherever a read-then-write dependency exists.**

- Every transaction above is short, touches a small known row set, and protects itself with optimistic version checks or `FOR UPDATE ... SKIP LOCKED`; under `READ COMMITTED` these are correct and cheap.
- `REPEATABLE READ` is needed only for a multi-statement consistent read set; the model is designed not to have one on a hot path. A genuine need (for example an export) should be an explicit bounded read-only report.
- `SERIALIZABLE` is **not** recommended for the MVP: it adds serialization-failure retry loops, and hidden retry control flow makes "explicit retry" semantics hard to reason about. Correctness already comes from unique constraints, foreign keys, version compare-and-swap, and the outbox. Revisit only with **measured** evidence of a specific anomaly, recorded as an ADR in `docs/decisions/`.
- Maintenance jobs (outbox sweeper, lease reaper, retention) should hold a session advisory lock (`pg_try_advisory_lock`) so one instance runs at a time. That is coordination, never lifecycle enforcement.

### 5.3 Avoiding long-running transactions

- **No connection may be held across a model or tool call.** No LLM, tool, MCP, provider HTTP request, queue publish, or user wait may occur inside an open transaction. Open after inputs are ready; commit and release before the external wait.
- No transaction may block on human approval: `needs_approval` is a persisted state, not an open transaction.
- Set `statement_timeout` and `lock_timeout` per role so a pathological statement fails instead of pinning a connection or lock.
- Set `idle_in_transaction_session_timeout` so leaked transactions are aborted server-side rather than holding snapshots and blocking vacuum.
- Batch maintenance work in bounded chunks with commits between them; never delete an unbounded row set in one transaction.
- Never read-modify-write a large payload inside a lifecycle transaction: store a reference (§3.1) and keep the row small.

### 5.4 Dispatcher claim query (recommended mechanism)

**Illustrative DDL sketch — not a migration, not applied anywhere.**

```sql
-- Sketch: claim a bounded batch of dispatch intents that are claimable now.
WITH claimable AS (
    SELECT id
      FROM outbox
     WHERE status = 'pending'
       AND next_attempt_at <= now()
     ORDER BY next_attempt_at, id
     FOR UPDATE SKIP LOCKED
     LIMIT $1
)
UPDATE outbox o
   SET status           = 'claimed',
       lease_owner      = $2,
       lease_expires_at = now() + $3::interval,
       claimed_at       = now(),
       attempt_count    = o.attempt_count + 1
  FROM claimable c
 WHERE o.id = c.id
RETURNING o.id, o.task_id, o.attempt_count;
```

`FOR UPDATE SKIP LOCKED` lets multiple dispatchers claim disjoint batches without contention or duplicate delivery from the claim step itself.

**At-least-once consequence, stated explicitly.** This guarantees *at least* one delivery attempt, never exactly one: a dispatcher may deliver and crash before committing `delivered`, the lease expires, and the row is claimed again. Therefore **every worker handler must be idempotent**, keyed on `task_steps.idempotency_key` plus attempt/lease bookkeeping; `ARCHITECTURE.md` and `PROJECT_CONTEXT.md` both state that delivery may be at-least-once and that exactly-once must not be promised without a proven mechanism. Expired leases are reclaimed by sweeping `status = 'claimed' AND lease_expires_at < now()`, which increments `attempt_count` and routes the row to `dead_letter` at `max_attempts`. Re-drive of a dead-letter row is an operator action recorded in `audit_events` that creates a **new** outbox row and a new explicit attempt; it never mutates a terminal task's history.

## 6. Indexing

**These are hypotheses, not findings.** `ARCHITECTURE.md` requires indexes to be based on **measured query patterns**; no query workload exists yet, so every index below is **Proposed** and must be validated with `EXPLAIN (ANALYZE, BUFFERS)` against representative data and row counts. Do not add an index merely because a column is filterable.

| # | Proposed index | Table | Justifying query pattern |
|---|---|---|---|
| 1 | `(owner_id, state, updated_at DESC)` | `tasks` | Dashboard/CLI list view filtered by owner and state, newest first |
| 2 | `(state, updated_at)` | `tasks` | Dispatcher/reaper sweeps; detecting tasks stuck in `running` past a deadline |
| 3 | `(finished_at) WHERE is_terminal` | `tasks` | Retention sweeps over terminal tasks by age; a small partial index |
| 4 | `(next_attempt_at, id) WHERE status = 'pending'` | `outbox` | The dispatcher claim query (§5.4); partial index keeps the working set claimable-only |
| 5 | `(lease_expires_at) WHERE status = 'claimed'` | `outbox` | Reclaiming leases expired by a dispatcher or worker crash |
| 6 | `(task_id, created_at DESC)` | `outbox` | Dispatch history for one task; duplicate-dispatch investigation |
| 7 | `(task_id, occurred_at)` | `task_transitions` | Task timeline and lifecycle replay; the most-read task-scoped history |
| 8 | `(correlation_id) WHERE correlation_id IS NOT NULL` | `task_transitions` | Cross-component trace reconstruction from a correlation ID |
| 9 | UNIQUE `(task_id, attempt_number)` | `task_attempts` | Correctness, not only lookup: exactly one row per attempt number |
| 10 | UNIQUE `(task_id) WHERE ended_at IS NULL` | `task_attempts` | Enforces at most one in-flight attempt per task (§3.3) |
| 11 | UNIQUE `(attempt_id, step_key)` | `task_steps` | Resume logic: did this stage already run in this attempt? |
| 12 | UNIQUE `(idempotency_key)` | `task_steps` | Idempotent redelivery: the conflict target that makes duplicates safe |
| 13 | `(task_id, status)` | `task_steps` | Task-detail progress rendering; finding incomplete steps on resume |
| 14 | `(task_id) WHERE decision IS NULL` | `approvals` | "Is a decision pending?" — the check the approval endpoint must make. Partial index keeps it tiny |
| 15 | `(target_type, target_id, occurred_at DESC)` | `audit_events` | Per-target audit history, e.g. every action against one task |
| 16 | `(task_id, occurred_at DESC) WHERE task_id IS NOT NULL` | `audit_events` | Task-scoped audit view; incident investigation |
| 17 | `(correlation_id) WHERE correlation_id IS NOT NULL` | `audit_events` | Trace reconstruction across API, worker, and tools |
| 18 | `(actor_id, occurred_at DESC)` | `audit_events` | "What did this actor do?" security-review queries |
| 19 | UNIQUE `(task_id, seq)` | `task_events` | **Correctness, not only lookup:** guarantees a gapless, duplicate-free per-task sequence, which is what makes `Last-Event-ID` replay trustworthy (`docs/API_CONTRACTS.md` §7.2). Also serves the replay read itself |
| 20 | `(occurred_at) WHERE task_id IS NOT NULL` | `task_events` | Retention pruning of the highest-write table in the schema (§9) |
| 21 | `(correlation_id) WHERE correlation_id IS NOT NULL` | `task_events` | Joining the client-visible stream to `audit_events` for incident reconstruction |

**Further hypotheses, not yet justified:** a tenant prefix on index 1 if tenancy is adopted; `(worker_id)` on `task_attempts` for per-worker diagnostics; `(intent_type, status)` on `outbox` if cancellation/resume intents need separate sweeps. Do not create these speculatively.

### 6.1 Anti-pattern warning

- **Speculative indexing is a defect, not a safety margin.** Every index adds write amplification on the highest-write tables (`tasks`, `outbox`, `audit_events`), consumes cache, and can be chosen by the planner in a way that makes a query slower.
- Never index every column "just in case", and never expect useful selectivity from a low-cardinality column alone on a large table: `state` has seven values, so it is useful only with a selective companion column or as a partial index.
- Do not duplicate a prefix: `(owner_id, state, updated_at)` already serves owner-only lookups, so a separate `(owner_id)` index is usually redundant.
- Every index must name the query it serves and be re-verified when that query changes; an index whose query no longer exists is dropped in a migration.
- Measure before and after, with the specific `EXPLAIN` plan, not a general claim that "indexes made it faster".
- Unused-index and index-bloat checks belong in operational review, not here.

## 7. Connection pooling and query bounds

**Proposed** guidance. The initial API uses a bounded SQLx pool (10 connections, 5 s acquire timeout) and a 2 s readiness deadline. Role-specific pool sizing and capacity numbers have not been measured and must be based on workload evidence.

### 7.1 Sizing and lifetime

- Pool sizes are bounded by database `max_connections`, which is shared with migrations, maintenance, metrics, and operator sessions; application pools must not assume they own every connection.
- The **API pool** and the **worker pool** are sized separately from measured concurrency and per-query latency, each with a small overflow margin. A pool larger than the database can truly serve in parallel increases contention rather than throughput.
- **Bound the acquisition wait** and fail fast with a stable error code when the pool is exhausted, instead of queueing requests past their deadline.
- **Per-request lifetime:** acquire lazily at the first statement, never at request start; release before the response is returned; never hold a connection across an `await` that is not a database operation.
- Monitor pool saturation, wait time, and connection errors as first-class metrics; `PERFORMANCE.md` and `TESTING.md` both require pool-saturation measurement.

### 7.2 The cardinal rule: no connection across a model or tool call

**No database connection and no open transaction may be held while awaiting an LLM, a graph stage, a tool, an MCP server, or any other external call.** Those latencies are seconds to minutes; a handful of such holds exhausts any pool and stalls the API regardless of configuration. The correct pattern is: persist intent and inputs, commit and release, perform the external call, then reacquire to persist the result. `ARCHITECTURE.md` requires short handlers and correct async I/O, and `PERFORMANCE.md` requires API latency to be reported separately from model/tool latency — holding a connection across an external wait is exactly how those become conflated.

### 7.3 Query bounds

- Per-role `statement_timeout` and `lock_timeout` so no statement runs or blocks unbounded.
- `idle_in_transaction_session_timeout` so abandoned transactions are reclaimed.
- An explicit `LIMIT` on every list and sweep query; no unbounded `SELECT` on `tasks`, `task_transitions`, or `audit_events`.
- Bounded result payloads: list queries never select large JSONB or payload columns.
- Long analytical or export queries would run against a read replica if one is ever provisioned — **Unresolved decision**; nothing is provisioned today.

### 7.4 Separate credentials and least privilege

The API role and the worker role are **separate database roles with separate credentials and separate pools** (`ARCHITECTURE.md`, `SECURITY.md`).

- API role: `SELECT`/`INSERT` on `tasks`, `task_transitions`, `task_events`, `approvals`, `audit_events`, `outbox`; `SELECT` on `task_attempts`/`task_steps`; `UPDATE` limited to the columns it legitimately writes (cancellation request, approvals).
- Worker role: `UPDATE` on `tasks` state/attempt columns; `INSERT` on `task_attempts`, `task_steps`, `task_transitions`, `audit_events`; `UPDATE` on `outbox` claim/lease columns.
- Neither role owns tables, may `DROP`/`ALTER`, or may disable triggers. Migrations run under a separate migration role, and a dedicated retention role owns the deletion procedure (§9).
- Credentials come from a secret manager in deployed environments and environment variables locally — **never** from source control (`SECURITY.md`).

## 8. Migrations

**SQLx migrations live under `backend/migrations/` and are embedded in the binary. Migration `0001_initial` is empty; `0002` to `0005` create the tables listed under "(implemented)" in §3. Apply migrations explicitly with `docker compose run --rm backend devflow-api migrate`; application startup does not run them.**

### 8.1 Requirements

- **Versioned:** every change has an immutable ordered identity, applied exactly once per environment, tracked in a migrations table.
- **Reviewed:** a migration is code — reviewed for correctness, lock behavior, and data-volume impact before it touches a shared environment. Destructive or locking changes require explicit owner awareness.
- **Forward-compatible:** no migration may require schema and application code to change atomically. Deploy order is: schema change both old and new code tolerate, then code, then cleanup.
- **Deterministic:** re-running against an already-migrated database is a no-op by construction.
- **Tested:** applied to a fresh database and to a copy of a populated one; the resulting schema is compared against the model; the previous application version is verified to still work after the expand step.

### 8.2 Expand/contract for zero-downtime changes

The recommended **Proposed** pattern:

1. **Expand:** add the new nullable column/table/index with no application dependence. (`ADD COLUMN` with a non-constant default, or `CREATE INDEX` without `CONCURRENTLY`, can take a long lock; `CREATE INDEX CONCURRENTLY` cannot run inside a transaction block, which constrains how the tool wraps the migration.)
2. **Migrate:** backfill in bounded batches outside one long transaction. Add constraints `NOT VALID` first, then `VALIDATE CONSTRAINT` separately so validation takes a weaker lock.
3. **Switch:** deploy code that reads and writes the new shape and tolerates both.
4. **Contract:** after the old code is gone and the new path is verified, drop the old column/constraint/index in a separate, later migration.

### 8.3 Making destructive changes safe

- Never combine a destructive change and an application change in one step.
- Use add-new / dual-write / backfill / verify / stop-reading-old / drop, and avoid `RENAME COLUMN` during a rolling deploy, which is effectively destructive to old code.
- Dropping a column or table requires proof nothing reads it (code search plus measured query logs), a verified backup, and owner approval.
- Deleting data inside a migration is a retention decision (§9), not a routine schema change.

### 8.4 Rollback policy

- **Roll forward is the default.** Down-migrations are risky because they cannot restore data a forward migration dropped, transformed, or truncated: recreating a dropped column yields an empty column, not the original data.
- Every migration states in its own text whether it is reversible and, if so, what the down path loses.
- Destructive migrations require a tested restore path (§10), not a down-migration.
- Structural changes are made in an expand phase the previous application version tolerates, so "roll back the code, leave the schema" is viable without a down-migration.

### 8.5 Migration tool — **Accepted: SQLx migrations**

Changed on 2026-12-18 by [`decisions/0012`](decisions/0012-rust-backend-and-tauri-clients.md), which amends [`decisions/0008`](decisions/0008-database-identity-and-migrations.md). Plain versioned SQL files under `backend/migrations/`, applied by `sqlx::migrate!`, tracked in `_sqlx_migrations` with a checksum per file. SQL is written and reviewed by hand; an applied migration is never edited. Data access is SQLx with bound parameters. The session and transaction rules of [`decisions/0011`](decisions/0011-data-access-layer.md) still apply: one transaction per unit of work, explicit loading, bounded pools.

## 9. Retention, deletion and privacy

**The windows below were accepted by the owner on 2026-12-18** ([`decisions/0006`](decisions/0006-data-retention-and-privacy.md)). This is not legal advice. Raw prompts and model replies are not retained, and erasure keeps the anonymised decision fact. `devflow-api prune` (§9.6) enforces the windows and `devflow-api erase` (§9.3) erases on request, each when an operator runs it. Legal hold, operator access and regulatory obligations remain open.

### 9.1 Data classification

Classification uses the vocabulary from [`decisions/0006`](decisions/0006-data-retention-and-privacy.md) (Accepted): Secret, Highly sensitive, Sensitive, Operational. That record defines the classes and the minimization rules; the **per-class window values below are owned by this document**.

| Table / data | Classification | Default handling |
|---|---|---|
| `tasks.title`, `description` | Sensitive | Visible to the owner; not search-indexed in MVP |
| `tasks.request_payload_ref` | Highly sensitive | Stored by reference where possible; access-controlled; subject to retention |
| `tasks.state`, timestamps, counts | Operational | Retained with the task |
| `task_transitions.reason`, `metadata` | Operational | Kept bounded and free of secrets |
| `task_attempts.error_*`, `worker_id`, `checkpoint_ref` | Operational | Retained per policy |
| `task_steps.outputs_summary` | Highly sensitive | Bounded and redaction-aware; pruned before lifecycle rows |
| `task_steps.outputs_ref`, `artifacts.content_ref` | Highly sensitive | **Proposed:** pruned first |
| `approvals.requested_scope`, `decision_reason` | Sensitive | Retained with audit policy |
| `task_events.payload` | Operational, content-free by default | Redacted by construction; **highest write volume**; pruned on its own shorter window |
| `audit_events.payload` | Operational, content-free by default | Redacted by construction; retained longest; append-only by default |
| Credentials, provider keys, tokens | Secret | Prohibited in any table (`SECURITY.md`) |

### 9.2 Accepted retention windows

| Data | Window (from terminal state) | Rationale |
|---|---|---|
| `outbox` rows, `delivered` | 7 days | Operational record; the task row is authoritative |
| `outbox` rows, `dead_letter` | 90 days or until an operator re-drives/rejects | Needs investigation time; still bounded |
| `task_steps.outputs_ref` / `artifacts` content | 30 days | Highest volume, most sensitive; pruned first |
| `task_events` rows | **90 days**, or a per-task row cap, whichever is reached first | The highest-write table in the schema. `Last-Event-ID` replay and incident reconstruction need recent history, not indefinite history; clients recover full state from the snapshot endpoint regardless, so a shorter window does **not** break reconnect correctness — it only narrows replay. The window is accepted (ADR 0006); the cap is **Proposed** |
| `task_steps` rows | 180 days | Supports resume and post-hoc verification |
| `task_attempts` | 365 days | Retry and incident analysis |
| `tasks`, `task_transitions` | 365 days after terminal | Enough history to investigate outcomes and approvals |
| `audit_events` | 730 days | Longest, for security investigation; may conflict with erasure rights (§9.4) |
| `sessions`, `personal_access_tokens` | 30 days after expiry or revocation | Ended credentials authorize nothing; `audit_events` keeps the record (owner decision, 2026-12-19) |
| Redis counters and caches | Minutes to hours, TTL-based | Ephemeral by definition |

**Pruning `task_events` must never break replay correctness.** A client whose `Last-Event-ID` has been pruned must receive the `snapshot_required` signal (`docs/API_CONTRACTS.md` §7.6) and re-fetch `GET /api/v1/tasks/{task_id}` rather than silently receiving a stream with a gap. Test this path explicitly.

These windows are enforced by `devflow-api prune` (§9.6), which nothing runs on a schedule. The per-task `task_events` cap is not built.

Added by migration `0011` (ADR 0005, ADR 0006): `tasks.answer` (the final answer, cleared after the outputs window) and `model_calls` (counts and timing per model call, no text, pruned after the steps window and with its task).

### 9.3 Deletion and erasure procedure

`devflow-api erase user NAME` and `devflow-api erase task ID` are the only erasure path; there is no HTTP endpoint. Each is a dry run unless `--apply`, and runs in one transaction. Design and limits: [`superpowers/specs/2026-12-21-erasure-design.md`](superpowers/specs/2026-12-21-erasure-design.md).

- **Task:** its whole retry chain goes: checkpoint rows, then the `tasks` rows and everything that cascades from them.
- **User:** their tasks (and others' retries of them) go; the reasons they typed on other people's tasks are cleared; sessions, tokens, sign-in codes, idempotency keys and memberships are deleted; the files they uploaded are deleted, in shared workspaces too; a workspace nobody else uses is deleted with its files and a shared one is renamed; the `users` row is overwritten and deactivated.
- `audit_events` rows stay. One `erasure.applied` row records the scope, public ID and counts.
- It refuses while a task in scope is `running`.
- Migration `0014` lets the `task_events` append-only trigger pass while `devflow.erasure` is set.
- Not covered: database backups and logs already written.

### 9.4 Audit immutability versus deletion rights

- An append-only audit trail is a security requirement (`SECURITY.md` requires enough history to investigate failures and approvals) and erasure is a privacy obligation; they genuinely conflict when an audit row identifies a person.
- **Proposed resolution:** keep audit rows content-free and reference-bearing — actor identifiers as FKs or pseudonymous references, never embedded personal content — so an erasure can **tombstone the reference** (null or pseudonymize `actor_id`, set `payload_redacted = true`, clear `payload`) while the event's existence, action, target type, outcome, and timestamp stay verifiable. The trail remains a sequence of facts; the link to an individual is severed.
- **Proposed alternative:** separate actor identity into its own table so identity erasure and event retention are independent operations. **Crypto-shredding** (per-subject keys, destroy the key) is another option to evaluate; it adds key-management risk and is **Proposed**, not decided.
- **Legal hold** — whether some audit rows are retained indefinitely and exempt from erasure — is an **Unresolved decision**.
- Whatever is chosen must be documented in `SECURITY.md` and approved before production. This document does not make that decision.

### 9.5 Pruning checkpoints and step outputs

- Workflow checkpoints and large step outputs dominate storage growth and carry the most sensitive content; prune them **aggressively and first** (30 days from terminal, ADR 0006).
- Prune only for **terminal** tasks, or attempts that have ended and cannot resume. Never prune the checkpoint of a task still `running`, `needs_approval`, or `blocked`.
- Pruning writes an audit event and nulls the reference rather than deleting the step row, preserving that the step ran, its duration, and its outcome.
- Checkpoint pruning is not queue delivery: `SPEC.md` states that checkpoints support graph recovery but do not by themselves guarantee reliable queue delivery.

### 9.6 The prune command

`devflow-api prune` is a dry run that prints a count per step and table; `devflow-api prune --apply` deletes. Nothing runs it automatically. Each window is a `DEVFLOW_RETAIN_*_DAYS` setting (`.env.example`) defaulting to §9.2; a value under 1 day, or an outputs window longer than the task window, is refused. Under Compose, `compose.yaml` passes each through to the backend when it is set in the shell or `.env`; otherwise the default applies. A task ages from `finished_at`, which only a terminal task has, so a `queued`, `running`, `needs_approval` or `blocked` task loses nothing however old it is. In order, each step in batches of 500 with a commit and a 60-second statement timeout per batch:

| Step | Deleted when | What happens |
|---|---|---|
| `outbox_delivered`, `outbox_dead_letter` | `delivered_at` or `dead_lettered_at` older than 7 or 90 days, and the task is terminal | Rows deleted |
| `outputs` | Task finished more than 30 days ago | `checkpoints`, `checkpoint_blobs` and `checkpoint_writes` rows whose `thread_id` is the task's hyphenated `public_id` are deleted; `task_steps.outputs_ref` and `outputs_summary` are set to null and the step row is kept |
| `events` | 90 days | All of a task's `task_events` in one statement, so a resume with a pruned `Last-Event-ID` gets `snapshot_required`, never a stream with a gap |
| `steps` | 180 days | `task_steps` rows |
| `tasks` | 365 days | `DELETE FROM tasks`: its attempts, transitions, approvals, `idempotency_keys` and anything left cascade in that one statement, which is the only way attempts go. `audit_events` rows that name the task stay |
| `audit` | `occurred_at` older than 730 days | `audit_events` rows |
| `credentials` | Expired or revoked, whichever came first, more than 30 days ago | `sessions` and `personal_access_tokens` rows, one statement per table |

With `--apply`, one `audit_events` row (`retention.pruned`, actor `system`) records the counts and windows and nothing else. A dry run counts each step against the current rows, so its `tasks` counts include rows an earlier step would delete first. `tasks.request_payload_ref` content is not handled. A run that fails part-way keeps the batches already committed and writes no audit row.

## 10. Backup, restore and recovery

**No backup exists.** There is no provisioned database, no backup job, no WAL archiving configuration, no snapshot schedule, and no restore drill in this repository. Everything below is a **requirement** with **Proposed** values.

### 10.1 Requirements

- **Backups (Proposed):** daily full backup plus continuous WAL archiving enabling point-in-time recovery; retain daily 14 days, weekly 8 weeks, monthly 12 months; encrypted at rest and in transit; access restricted to the operator role.
- **Point-in-time recovery (required):** the ability to restore to an arbitrary timestamp within the window — the only viable recovery from an accidental destructive migration or a bad deletion run. A backup without tested PITR does not satisfy this.
- **Restore verification (required): a restore must be tested, not assumed.** Restore to an isolated instance, run a documented verification (row counts and freshness for `tasks`, `task_transitions`, `outbox`, `audit_events`; foreign-key integrity; an application smoke test), and record the date, operator, restore point, and observed result. **Proposed:** quarterly drills, plus a drill after any change to backup tooling or topology.
- **RPO/RTO (Proposed):** RPO 5 minutes via WAL archiving, RTO 4 hours including verification. These are targets to validate in the first drill, not measured results.
- A restore is not the only recovery mechanism: logical corruption from a bad migration is repaired forward, plus a targeted restore into a scratch database, never by restoring over production.

### 10.2 How restore interacts with the outbox and in-flight leases

A restore rewinds time, so everything that depends on "now" must be re-derived rather than trusted:

- **Leases are meaningless after a restore.** Every `outbox` row with `status = 'claimed'` names a `lease_owner` that may no longer exist. Recovery must **expire all claimed leases** (set `lease_expires_at` in the past, or reset to `pending`) before dispatch resumes; otherwise work is either stranded behind a lease that never expires, or double-delivered without the guard the lease provided.
- **In-flight attempts must be closed explicitly.** Any `task_attempts` row with `ended_at IS NULL` describes an attempt whose outcome was lost. Mark it `abandoned` with an error class, correct the task state with a recorded transition if needed, and only then allow a new explicit attempt. A task left `running` with no live worker will otherwise sit forever.
- **Expect a redelivery storm.** A large batch of `pending` rows may become claimable at once; reintroduce dispatch traffic gradually (rate-limited dispatcher, bounded batch size) so a restart does not overwhelm the worker pool or providers.
- **Duplicate work after restore is expected and must be safe** — this is the strongest practical argument for `task_steps.idempotency_key`.
- **Never point a restored copy at production credentials or queues** during verification.
- **Fence after failover:** if a replica is promoted, fence connections to the old primary so two writers cannot both accept tasks; split-brain ownership produces duplicate execution and contradictory history.
- **Recovery is not complete until the audit trail says so.** Record the restore, recovery actions, and lease/attempt reconciliation in `audit_events` with operator identity and correlation ID.

## 11. Performance considerations

No latency target is met until it is **measured**; [`PERFORMANCE.md`](PERFORMANCE.md) is authoritative for budgets and the benchmark protocol, where the only measurement so far is a local load test of API reads and submission.

### 11.1 Expected hot paths

| Path | Access pattern | Design implication |
|---|---|---|
| `POST /api/v1/tasks` | One short transaction: task + transition + audit + outbox | Must stay small and bounded; no external calls inside it |
| `GET /api/v1/tasks/{id}` | Point read by primary key, small row | Never select payload/JSONB blobs; no joins needed for the snapshot |
| Task list | Owner + state + `updated_at DESC` | Served by index 1; keyset pagination, not `OFFSET` |
| SSE event stream | Append-only tail read of persisted events per task | Bounded polling or `LISTEN`/`NOTIFY`; never holds a connection while idle |
| Dispatcher claim | Bounded `FOR UPDATE SKIP LOCKED` batch | Small batches, short transaction (§5.4) |
| Worker step write | Insert with `ON CONFLICT` on the idempotency key | One small transaction per step, no external wait inside it |
| Audit append | High-volume insert-only | Keep the row narrow; do not index every column (§6.1) |
| Task detail timeline | `task_transitions` by `(task_id, occurred_at)` | Served by index 7; paginate long histories |

### 11.2 Avoiding N+1 access from the API

- A list endpoint fetches what it renders in **one** query with the needed columns, or a bounded number of queries batched by identifier — never one query per row for owner, attempt count, or latest state.
- "Latest transition", "current attempt", and "pending approval" are served by denormalized columns on `tasks` (§3.1) or one grouped query, not a per-row subquery loop in application code.
- Batch enrichment by identifier list, capped at the page size.
- Watch for ORM lazy loading: whichever access layer is chosen (**Unresolved decision**, §12), lazy relationship loading on a list endpoint is the most common source of N+1 and must be disabled or explicitly bounded.

### 11.3 Not loading large payloads for list views

- List queries select an explicit column list: never `SELECT *`, never `request_payload_ref` content, `task_steps.outputs_summary`, or `audit_events.payload`.
- Large results live behind references (§3.8) and are fetched only by the detail endpoint that needs them, with authorization checked at that moment.
- If a list needs a preview, store a bounded purpose-built summary column rather than trimming a large document at read time.

### 11.4 Pagination

- **Proposed:** keyset (seek) pagination on `(updated_at, id)` for task lists, matching index 1's ordering — stable under concurrent inserts and not degrading with page depth.
- `OFFSET` is acceptable only for small, stable, admin-facing result sets and must carry an explicit maximum offset.
- Transition and audit timelines paginate on `(occurred_at, id)` with a bounded page size.
- Every paginated response states its ordering key and exposes an opaque cursor built from it, not a raw count.

### 11.5 Read models

- **Do not build a read model, materialized view, or search index speculatively.** None exists and there is no measured need.
- Introduce one only when a specific measured query pattern cannot meet its budget after indexing. The proposal must include the invalidation trigger required by §2.3, the staleness the UI tolerates, and the consistency cost.
- Any read model's consistency rule is explicit: updated in the same transaction as its source (strong), or reconciled on a bounded schedule with documented staleness.

## 12. Open decisions requiring the owner

None may be resolved implicitly in code, and none is resolved by this document. **Decisions 1–3, 5, 7 and 10 are accepted** and are recorded here for traceability; 6 is partly open, 9 is deferred, and the rest remain open.

| # | Decision | Status | Resolution or consequence of deferral |
|---|---|---|---|
| 1 | **Database driver** | **ACCEPTED 2026-12-18** | **SQLx**, replacing SQLAlchemy and `asyncpg` (ADR 0012). Transaction conventions are owned by [`decisions/0011`](decisions/0011-data-access-layer.md) |
| 2 | **Migration tool** | **ACCEPTED 2026-12-18** | **SQLx migrations** (§8.5) |
| 3 | **Tenancy model** | **ACCEPTED 2026-10-13** | **A workspace is the isolation boundary, with an owning user.** `tasks.workspace_id` is non-null and every query is scoped by it; a client never supplies it. See [`decisions/0003`](decisions/0003-auth-and-tenancy.md). Roles are `owner`, `member`, `viewer` (ADR 0015). |
| 4 | **Row-level security** | **Open** | Whether RLS is adopted in addition to application-level scoping. If used, every table needs policies and every pooled connection needs correct workspace context — a misconfiguration leaks across workspaces. Not required for the MVP; application-level scoping is the accepted mechanism |
| 5 | **Retention windows** | **ACCEPTED 2026-12-18** | §9.2 ([`decisions/0006`](decisions/0006-data-retention-and-privacy.md)), enforced by the manual `devflow-api prune` (§9.6) |
| 6 | **Audit append-only, with or without legal hold** | **Partly open** | Erasure anonymises the decision fact (ADR 0006); legal hold is undecided |
| 7 | **Primary-key strategy** | **ACCEPTED 2026-10-13** | **Internal `bigint` identity primary key plus a separate public UUIDv7 `public_id`.** The internal key is never exposed. See §3.1 and [`decisions/0008`](decisions/0008-database-identity-and-migrations.md) |
| 8 | **Request/result payload storage** | **Open** | Inline `jsonb` vs object storage by reference vs hybrid by size threshold. Affects backup size, restore time, deletion completeness (§9.3), and retention scope |
| 9 | **Redis usage** | **DEFERRED 2026-10-13** | **Redis is not required for correctness** and is not used in the first implementation. Anything later placed in Redis must stay reconstructible from PostgreSQL (§2.2). See [`decisions/0002`](decisions/0002-durable-job-dispatch.md) |
| 10 | **Checkpoint storage** | **ACCEPTED 2026-12-18** | PostgreSQL, with tables owned by SQLx migrations ([`decisions/0014`](decisions/0014-agent-checkpoint-storage.md)). Pruned by `devflow-api prune` (§9.6) |
| 11 | **Read replica for reporting** | **Open** | Determines whether long analytical queries can be isolated from the task API |
| 12 | **Backup RPO/RTO and drill cadence** | **Open** | The §10 values, or owner-specified. An untested restore is not a recovery plan |

Each remaining decision, once made, should be recorded as an ADR in `docs/decisions/` and the affected sections of this document updated in the same change set. See [`decisions/README.md`](decisions/README.md) for the status vocabulary and the current index: **`0001`–`0016` are Accepted.**

## 13. Related documents

- [`../SPEC.md`](../SPEC.md) — task states, allowed transitions, terminal states, error semantics; authoritative for lifecycle, and this document must not contradict it.
- [`../ARCHITECTURE.md`](../ARCHITECTURE.md) — persistence strategy, transactions, dispatch durability, migrations, pooling, indexing, timeouts.
- [`../PRD.md`](../PRD.md) — product scope, acceptance criteria, performance budgets.
- [`../PROJECT_CONTEXT.md`](../PROJECT_CONTEXT.md) — verified repository state, source-of-truth map, conflict-resolution order.
- [`API_CONTRACTS.md`](API_CONTRACTS.md) — API conventions, error envelope, correlation IDs, SSE contract.
- [`AGENT_RUNTIME.md`](AGENT_RUNTIME.md) — workflow stages, execution bounds, failure handling, and checkpoint semantics that `task_steps` and `task_attempts` support.
- [`SECURITY.md`](SECURITY.md) — authorization, secrets, redaction, audit expectations, and the requirement to define retention and deletion before production.
- [`THREAT_MODEL.md`](THREAT_MODEL.md) — trust boundaries and residual risk relevant to audit and data ownership.
- [`TESTING.md`](TESTING.md) — test levels for lifecycle, dispatch durability, duplicate delivery, and restart/recovery that validate this data model.
- [`PERFORMANCE.md`](PERFORMANCE.md) — authoritative budgets and benchmark protocol; the indexing and pooling claims here remain hypotheses until measured against it.
