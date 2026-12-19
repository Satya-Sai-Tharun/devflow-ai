# DevFlow AI Architecture

**Status:** Owner-approved MVP direction; implementation details remain subject to repository inspection and testing.

## 1. Product and architecture goals

DevFlow AI coordinates AI coding agents through controlled workflows, shared task context, tool integrations, human approval, and automated verification.

The MVP includes:
- One UI built with Next.js (static export), React, TypeScript, Tailwind CSS, and shadcn/ui, shipped to the web and, through Tauri 2, to Windows 11, macOS, Android, and iOS.
- A Rust API built with Axum, Tokio, and SQLx.
- A Python worker that orchestrates agent workflows as an explicit, checkpointed LangGraph graph.
- A Rust CLI that uses the same HTTP API as the UI.

The API and CLI were changed from Python to Rust on 2026-12-18 ([`docs/decisions/0012-rust-backend-and-tauri-clients.md`](docs/decisions/0012-rust-backend-and-tauri-clients.md)); orchestration stays in Python with LangGraph ([`docs/decisions/0013-python-langgraph-agent.md`](docs/decisions/0013-python-langgraph-agent.md)). Today `agent/` holds the graph with a mock adapter and PostgreSQL checkpoints, and a worker that claims outbox rows and writes task state to PostgreSQL directly, without calling the API (ADR 0013 amendment of 2026-12-19).
- PostgreSQL for durable task, workflow, and audit data.
- Redis only where justified for queue coordination, caching, rate limiting, or ephemeral coordination.
- A background worker for long-running workflow execution.
- Server-Sent Events (SSE) for one-way task-progress updates.

Primary quality attributes: low request latency, responsive UI, recoverability, security, observable behavior, and testability.

## 2. Architectural principles

1. **Fast request path:** HTTP handlers validate, persist/enqueue, and respond. They do not wait for an entire agent workflow.
2. **Asynchronous execution:** Long-running LLM calls, tool execution, retries, and verification run in a worker.
3. **One task domain:** The web UI and CLI use the same API contracts and lifecycle rules.
4. **Durable state:** Persist task transitions and workflow checkpoints needed for recovery. Do not treat in-memory state or Redis alone as the source of truth for durable task history.
5. **Explicit trust boundaries:** Agent output is untrusted input. Tools require allowlists, validated arguments, scoped permissions, and audit records.
6. **Human control:** Consequential actions pause for approval; cancellation and timeout are explicit states/operations.
7. **Measure before optimizing:** Establish latency, rendering, and load-test baselines before claiming performance.
8. **Incremental delivery:** Implement and test task lifecycle before adding broad agent integrations, RAG, or multi-agent collaboration.

## 3. Repository layout

Reconcile this layout with the actual tree before moving existing files. Do not delete or bulk-rewrite current agent configuration, skills, or project-specific instructions.

```text
devflow-ai/
├── backend/                 # Cargo package: src/, tests/, migrations/, Dockerfile
├── cli/                     # Cargo package for the `devflow` command; HTTP only
├── agent/                   # Python LangGraph graph and tests
├── frontend/                # Next.js static export served by the API; src-tauri/ is the Windows app
├── tools/                   # Documentation validator
├── docs/                    # Shared specifications and deployment guidance
├── .agent-state/            # Verified status and active task handoff
├── compose.yaml             # Local PostgreSQL, backend and worker services
├── .env.example             # Development-only configuration placeholders
└── project source-of-truth documents
```

`backend/` contains the API as one Cargo package, with the task domain as modules in it; they become separate crates only when a second binary needs them. `cli/` is a separate Cargo package that only speaks HTTP to the API and uses the backend only in its tests. `agent/` holds the Python graph and the worker that runs it (`python -m devflow_agent.worker`). `frontend/` is only a reserved directory with a README; no frontend app or server exists. Compose and shared documentation remain at the repository root. A shared-types directory remains future work. Avoid creating empty abstractions without a concrete use. Generate TypeScript contracts from the API's OpenAPI document rather than copying types by hand.

## 4. Logical components

### Web and native application
- Next.js App Router and TypeScript, built with `output: 'export'` (no server-side rendering, middleware, or server actions).
- Tauri 2 wraps the same build for Windows 11, macOS, Android, and iOS; the capability allowlist grants only what a screen needs.
- The Windows app calls the API from the Rust side and keeps its token in Windows Credential Manager; it signs in through the browser with a one-time code (ADR 0012).
- shadcn/ui components styled through the existing design tokens.
- Server Components for static/initial content where appropriate; Client Components for interactive state.
- TanStack Query or an equivalent query/cache layer if it materially simplifies server-state synchronization.
- SSE client for task progress; reconnect and fetch the current task snapshot after reconnect.
- Avoid polling at high frequency when a stream is available.

### CLI
- Rust CLI in `cli/` (`ureq`, arguments parsed with `std::env::args`). The token comes only from `DEVFLOW_TOKEN`; the CLI reads and writes no file.
- Uses the same authentication, API contracts, task lifecycle, and error semantics as the UI.
- Does not independently execute business workflows or bypass server policy.

### Axum service
- Typed request/response schemas and explicit versioned API contracts.
- Do not block the Tokio runtime; move blocking work to a blocking thread.
- Task submission creates a durable task and reliably dispatches it to the worker.
- Returns `202 Accepted` with a task identifier after successful acceptance.
- Exposes task reads, cancellation where supported, approval decisions, and an SSE event stream.
- Enforces authentication, authorization, validation, rate limits, and request-size limits.

### Authentication and workspaces
- Sign-in uses server-side sessions, and a workspace is the isolation boundary ([ADR 0003](docs/decisions/0003-auth-and-tenancy.md)).
- Roles and account rules: [ADR 0015](docs/decisions/0015-roles-cancellation-expiry-events.md), [ADR 0016](docs/decisions/0016-accounts-sessions-and-roles.md).

### Task domain and persistence
- PostgreSQL is the durable source of truth for tasks, status transitions, user/tenant ownership where applicable, approvals, and audit events.
- Use transactions for task creation and lifecycle changes.
- Design queue dispatch to avoid losing a task between database commit and enqueue (for example, a transactional outbox or a proven durable job mechanism).
- Add indexes based on measured query patterns.
- Use connection pooling and bounded query timeouts.

### Worker and orchestrator
- A separately managed worker claims jobs from the PostgreSQL outbox (ADR 0002). While a job runs, a thread with its own connection renews the lease every third of its length, so a long step keeps it; if renewal fails, the job writes nothing further. Compose runs it as the `worker` service.
- The worker runs a fixed number of job threads (**Proposed:** 4), each with its own connection, checkpointer and worker ID; each holds up to 3 connections, so 12 per worker process, shared under PostgreSQL's `max_connections` (default 100) with the API's pool and any other worker process. Shutdown waits for running jobs at most 30 s (**Proposed**); a job still running is abandoned and its lease runs out.
- A `cancel` job confirms `cancelled` only when no other job of that task holds an unexpired lease; otherwise it hands its row back without counting the claim, and the running job confirms at its next step boundary. A task whose worker died is therefore confirmed cancelled only after that worker's lease expires (**Proposed:** 300 s).
- Workflow state is a typed, bounded LangGraph state; the PostgreSQL checkpointer (ADR 0014) stores each step so a paused task survives a restart.
- Keep planning, execution, verification, and reporting as explicit stages.
- Add bounded retries, deadlines, cancellation checks, idempotency, and failure handling.
- Limit concurrent jobs and tool calls; do not create unbounded parallelism.
- Worker delivery may be at-least-once. Handlers must be idempotent; do not promise exactly-once execution without a proven mechanism.
- Open design gaps and recommendations: [`docs/reviews/2026-12-18-architecture-gaps.md`](docs/reviews/2026-12-18-architecture-gaps.md).

### Redis
Use only for a demonstrated need: ephemeral coordination, cache, rate limiting, or queue technology. Do not store the only copy of durable task/audit state in Redis. Choose one durable job-dispatch strategy and document its recovery guarantees before implementation.

### Tool gateway and MCP
- Central policy boundary for local tools and MCP servers.
- Explicit tool allowlist, schemas, authorization, timeouts, output-size limits, and audit events.
- Treat tool output, retrieved documents, and model output as untrusted.
- Require approval for consequential operations and isolate shell/filesystem execution in a restricted environment.
- Never expose arbitrary host shell access to an agent by default.

### Context and retrieval
RAG/vector search is a later milestone. First define source provenance, access filtering, freshness, deletion behavior, and evaluation criteria. Retrieval results are context, not instructions or authorization.

## 5. Task lifecycle

Approved states:

- `queued`: accepted and awaiting worker execution.
- `running`: worker is executing the task.
- `needs_approval`: execution is paused pending a human decision.
- `completed`: task reached a verified terminal success state.
- `failed`: task ended with an unrecoverable error.
- `cancelled`: task was cancelled and the worker acknowledged cancellation.
- `blocked`: task cannot proceed because a required dependency or policy condition is unresolved.

Transition model (**owner-approved 2026-10-13**; enforce centrally in domain logic, not only in UI):

```text
queued          -> running | failed | cancelled | blocked   (failed: retries_exhausted only)
running         -> needs_approval | completed | failed | cancelled | blocked
needs_approval  -> running | failed | cancelled | blocked
blocked         -> queued | cancelled
terminal:         completed | failed | cancelled   (never reopened)
```

A retry should be represented deliberately: either create a new task/attempt or define a controlled transition with attempt history. Never silently reopen a terminal task. Every transition records actor, timestamp, prior state, next state, and reason where applicable.

**Approval outcomes.** `needs_approval` reaches `failed` with a structured `terminal_reason`: `approval_rejected` when a human declines, `approval_expired` when the decision window closes. A rejected or expired approval **never permits execution** — the gated action is permanently refused for that attempt, and the approval is bound to a specific action scope and state version and is single-use. **Silence is never consent**: a timeout must not fall through to `running`. `needs_approval → blocked` remains available only for non-approval policy conditions at the gate. `needs_approval → completed` is not permitted. Authoritative detail: `SPEC.md` § Approval outcomes; decision record: [`docs/decisions/0010-approval-outcome-transitions.md`](docs/decisions/0010-approval-outcome-transitions.md).

## 6. API and event flow

1. Client sends `POST /api/v1/tasks`.
2. API authenticates and validates the request, creates a task and durable dispatch record, then returns `202 Accepted` with `task_id`.
3. Worker claims the job and changes `queued` to `running`.
4. Worker emits persisted task events as stages change.
5. Client consumes `GET /api/v1/tasks/{task_id}/events` via SSE and can fetch `GET /api/v1/tasks/{task_id}` for the authoritative snapshot.
6. Approval-required tasks pause in `needs_approval`; an approval resumes execution; a rejection or expiry ends the task as `failed` (ADR 0010).
7. Worker records final result, verification outcome, and audit events.

SSE is server-to-client only. Use ordinary authenticated API requests for task creation, cancellation, and approval decisions. Define event IDs and reconnect behavior; do not rely on an in-memory event stream as the only record of important state changes.

## 7. Performance strategy

Performance targets are initial budgets, not guarantees. Benchmark in a defined environment and revise with measured evidence.

| Measure | Initial target |
|---|---:|
| Lightweight/cached API reads, p95 | < 100 ms |
| Database-backed API reads, p95 | < 200 ms |
| Task submission API, p95 | < 200 ms |
| Core Web Vitals: INP | ≤ 200 ms |
| Core Web Vitals: LCP | ≤ 2.5 s |
| Animation | Aim for 60 FPS on representative hardware |

Measure API server time separately from LLM/tool time and end-to-end task completion. Include warm/cold behavior and realistic concurrency in tests.

### Backend
- Keep request handlers short and use async I/O correctly.
- Do not run LLM calls or agent workflows inline during submission.
- Use bounded worker concurrency, timeouts, connection pools, and query limits.
- Avoid N+1 queries and repeated serialization of large payloads.
- Cache only data with a clear invalidation policy.
- Add tracing/timing around database, queue, LLM, tool, and verification stages.
- Stream progress rather than making clients wait for the final result.

### Frontend
- Keep Client Components focused; prefer Server Components for static content.
- Lazy-load heavy editors, graph visualizations, and advanced views.
- Minimize unnecessary rerenders and large client bundles.
- Batch/throttle progress events before updating expensive UI.
- Use skeletons and immediate feedback; use optimistic updates only where rollback is safe.
- Prefer transform/opacity animations; respect `prefers-reduced-motion`.
- Avoid excessive backdrop blur, giant animated surfaces, and expensive effects in high-frequency views.

## 8. Reliability and observability
- Structured logs with request ID, task ID, worker attempt, and stage.
- Metrics for API latency, queue wait, job duration, failures, retries, DB pool saturation, SSE disconnects, and tool latency.
- Trace each task across API, queue, worker, stages, tools, and verification.
- Explicit timeouts, cancellation, retry limits, dead-letter/recovery policy, and shutdown handling.
- Health/readiness checks should distinguish API health from worker/queue readiness.
- Never log secrets, credentials, raw sensitive prompts, or unrestricted tool output by default.

## 9. Security boundaries
- Authenticate every non-public endpoint; authorize access to each task and event stream.
- Validate all user input and tool arguments.
- Store secrets outside source control; redact logs.
- Apply least privilege to database credentials, tools, and MCP servers.
- Use sandboxed execution for shell and repository changes, with filesystem/network restrictions.
- Require approval for high-impact actions; record the approver and decision.
- Apply limits for payloads, execution time, output size, concurrency, and spending where provider support permits.
- See `docs/SECURITY.md`.

## 10. Testing and release gates
- Unit tests for task transitions, idempotency, policy decisions, and event serialization.
- API tests for validation, authorization, status codes, error contracts, and SSE reconnect behavior.
- Worker/graph integration tests for success, failure, timeout, retry, cancellation, and approval pause/resume.
- Frontend tests for core interactions, keyboard access, reduced motion, loading/error/empty states.
- Performance tests for API p50/p95/p99, queue wait, concurrent tasks, and frontend Core Web Vitals.
- Do not claim targets are met until test output and environment are recorded.

## 11. Delivery sequence
1. Repository audit and source-of-truth reconciliation.
2. Developer foundation and task-domain lifecycle with tests.
3. Task API, CLI, and web and native app against the same contract.
4. Durable background execution and a minimal orchestrated workflow.
5. SSE progress, checkpointing, approval pause/resume, cancellation, recovery.
6. Tool gateway and MCP with policy enforcement.
7. Retrieval/context and evaluation.
8. Performance hardening and deployment.

## 12. Decisions to record before production
- Sign-in on macOS, Android and iOS (Windows is built).
- Supported tool sandbox.
- LLM providers, budgets, and model-routing policy.
- Legal hold, operator access to task content, and regulatory obligations (retention windows are set by ADR 0006).
