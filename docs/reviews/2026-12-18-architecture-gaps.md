# Architecture gaps and ways to close them

Date: 2026-12-18. Follows [`2026-12-18-repository-review.md`](2026-12-18-repository-review.md). **Proposed** items are recommendations for the owner, not decisions.

> **Update, 2026-12-18:** the recommendation below to write the orchestrator in Rust was superseded by [ADR 0013](../decisions/0013-python-langgraph-agent.md): orchestration is Python with LangGraph. The rest of this snapshot is unchanged.

> **Update, 2026-12-18:** the owner accepted the proposals on roles, cancellation, expiry and event sequencing ([ADR 0015](../decisions/0015-roles-cancellation-expiry-events.md)).

## Status of the earlier review

| Finding | Status on 2026-12-18 |
|---|---|
| Docs validator never split lines | Fixed |
| `.env` not found from `backend/` | Fixed: the Rust loader searches parent directories |
| JSON logs dropped exceptions | Fixed: command failures and the readiness failure kind go through the logger. Configuration errors raised before logging starts print as plain text |
| `#` or `/` in the database password breaks Compose | Fixed 2026-12-19: Compose passes it in `PGPASSWORD`, outside the URL |
| Test database name mismatch | Fixed: the name is used as given and must end in `_test` |
| Readiness read migration files on every call | Fixed: migrations are embedded |
| One-second query timeouts | Fixed: 2 s readiness probe, 5 s pool acquire |
| Unused database variables in the backend container | Fixed |
| No CI | Workflow added; it has not run on GitHub yet |
| Approval rules contradict ADR 0010 | Fixed in the documents listed in that review |
| Schema gaps | Recommendations below |

## Frontend

Nothing exists yet.

| Gap | Simple way | Advanced way, and when |
|---|---|---|
| No app scaffold | Next.js static export in `frontend/`, Tauri 2 in `frontend/src-tauri/` | Shared UI package only if a second app appears |
| API types would be hand-copied | Generate an OpenAPI file from Rust (`utoipa`) and TypeScript types from it; fail CI on drift | Generated client with runtime validation when third parties use the API |
| Live progress on phones | SSE read in the Rust core; on resume, fetch the task snapshot, then reconnect with `Last-Event-ID` | Push notifications for approvals (APNs, FCM) when users miss them |
| Token storage on devices | OS keychain or keystore | Biometric unlock before an approval |
| Approval on a small screen | Full-screen review of the exact action, diff and expiry; no swipe-to-approve | Two-person approval for high-impact actions |
| Offline behaviour | Read-only cached list, clearly marked stale; never queue approvals offline | Sync engine only if offline editing becomes a requirement |
| Layout | Safe areas, 44 pt touch targets, bottom navigation under 768 px | Per-platform shortcuts and menus on desktop |
| Updates and release | Signed desktop updater; store releases for mobile | Staged rollout with a minimum supported client version |

## Backend

| Gap | Simple way | Advanced way, and when |
|---|---|---|
| No authentication or workspace check | Implement ADR 0003; deny by default; `404` for another workspace's task | OIDC for team deployment |
| Workspace roles undefined | **Proposed:** `owner`, `member`, `viewer`; only `owner` and `member` approve | Per-action policy rules |
| Nobody expires approvals | **Proposed:** the worker runs a periodic query that moves expired approvals to `failed` in one transaction | `pg_cron`, only if the worker is often down |
| Cancelling an unclaimed or paused task never finishes | **Proposed:** the API cancels `queued`, `blocked` and `needs_approval` tasks directly in the request transaction; only `running` tasks wait for the worker | None needed |
| Queue | PostgreSQL outbox claimed with `FOR UPDATE SKIP LOCKED` (ADR 0002); `LISTEN/NOTIFY` to avoid busy polling | A broker when measured throughput needs it |
| No session, token or idempotency tables | Add them in the Milestone 2 migration | Partition `task_events` by month when it is large |
| Progress events and sequence numbers conflict | **Proposed:** only durable events are sequenced; progress events carry no sequence and may be dropped | None needed |
| No rate limits or body limits | Axum body limit and a per-principal limiter | Limit at the reverse proxy |
| No tracing or metrics | `tracing` with request and task IDs | OpenTelemetry export |
| No load test | `oha` or `k6` against the submission path before any performance claim | Continuous benchmark in CI |

### Cost of running the server

| Simple way | Advanced way, and when |
|---|---|
| One small VPS: API, worker and PostgreSQL with Compose (ADR 0004) | Move PostgreSQL to a managed service when restore time matters |
| Serve the web build as static files from the reverse proxy or a CDN; no Node server | None needed |
| No Redis until a measurement calls for it | — |

## AI system

No agent, adapter or tool gateway exists.

| Gap | Simple way | Advanced way, and when |
|---|---|---|
| Orchestrator (was LangGraph) | An enum of stages (plan, execute, verify, report); one row per completed step; resume from the last row | Durable-execution engine if workflows branch heavily |
| Provider access from Rust | One trait with a fake and one HTTP adapter; typed handling of every stop reason, including refusal and truncation | Second provider behind the same trait |
| Token cost | Stable system prompt and tool list first so prompt caching applies; hard per-task token and money budget; record usage from every response | Batch API for offline evaluation; a cheaper model for classification once an evaluation shows quality holds |
| Tool safety | Deny by default, JSON-schema validation, timeouts and output limits, audit row per call | MCP servers behind the same gate |
| Sandbox (ADR 0009, Proposed) | No shell or repository writes until a sandbox is approved | Per-task container, then microVM |
| Prompt injection | Treat repository and tool text as data; approvals are bound to the exact action | Separate reader and actor model calls |
| Duplicate side effects on retry | Idempotency key per tool call, recorded before execution | Compensation steps for reversible tools |
| Evaluation | A small fixed task set with expected outcomes, run in CI with the fake adapter | Scheduled live-model evaluation with cost tracking |
| Retrieval | Not in the MVP | pgvector before any separate vector database |

## Order of work

1. Merge the Rust foundation and see CI pass.
2. Owner decides: roles, native sign-in, cancellation and expiry ownership, event sequencing, ADRs 0005, 0006, 0009.
3. Milestone 2: schema and task domain.
4. Milestones 3 and 4: API, CLI and the Tauri/web app.
5. Milestone 5 onward: worker, provider adapter, approvals, tools.
