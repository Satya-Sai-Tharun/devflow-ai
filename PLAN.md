# Development Plan

**Current direction:** Owner-selected MVP: Next.js + shadcn/ui dashboard, Rust (Axum, SQLx) backend, Python LangGraph agent worker, Rust CLI, Tauri 2 apps for Windows 11, macOS, Android and iOS, PostgreSQL, and Redis only where justified.

## Working rules
- `PRD.md` defines product scope and acceptance criteria.
- `SPEC.md` defines initial API/task contracts.
- `ARCHITECTURE.md` defines system boundaries and performance/reliability principles.
- `AGENTS.md` and existing tool-specific instructions define agent behavior.
- Preserve current skills, configurations, user changes, and repository-specific conventions.
- Each milestone has acceptance criteria and a testable handoff.
- Do not claim implementation, test success, or performance results without evidence.

## Milestone 0 — Documentation and decision alignment
- [x] Record the selected MVP interface and backend.
- [x] Define the fast request path and asynchronous worker principle.
- [x] Define an initial task lifecycle and performance budgets.
- [x] Reconcile every source-of-truth document with the actual local tree and existing instructions.
- [x] Confirm package managers/runtime versions and durable dispatch strategy — accepted in [`docs/decisions/0007`](docs/decisions/0007-runtime-and-package-managers.md) and [`0002`](docs/decisions/0002-durable-job-dispatch.md).

**Exit:** Consistent documents and visible remaining decisions. *(Documentation is reconciled; decision status is maintained in [`docs/decisions/`](docs/decisions/README.md).)*

### Milestone 0 deliverables (completed in this pass)
- [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) reconciled to the verified tree (it did not previously exist).
- [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) — source-of-truth map, ownership, staleness, and change-management rules.
- New specifications: [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md), [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md), [`docs/AGENT_RUNTIME.md`](docs/AGENT_RUNTIME.md), [`docs/DATABASE.md`](docs/DATABASE.md), [`docs/REQUIREMENTS_TRACEABILITY.md`](docs/REQUIREMENTS_TRACEABILITY.md).
- [`docs/decisions/`](docs/decisions/README.md) — ADRs 0001–0010 recording the previously unwritten decisions.
- One open specification gap surfaced and documented: rejected/expired approval transitions ([`0010`](docs/decisions/0010-approval-outcome-transitions.md)). This blocks Milestone 2 until decided.

### Decision status entering Milestone 1

**Owner decisions recorded 2026-10-13 and 2026-12-18.** All sixteen ADRs are **Accepted** (0005 and 0009 since 2026-12-20). The full index is in [`docs/decisions/README.md`](docs/decisions/README.md).

| Decision | ADR | Status | Must be resolved before | Why this early |
|---|---|---|---|---|
| Runtime versions and package managers | [0007](docs/decisions/0007-runtime-and-package-managers.md) | **Accepted** | Any scaffolding, lockfile, or CI | Rust with `cargo` (amended by 0012); Python 3.12 with `uv` for `agent/` (0013); Node 22 LTS + `npm` for the UI; single monorepo |
| Authentication and tenancy | [0003](docs/decisions/0003-auth-and-tenancy.md) | **Accepted** | **Milestone 2 schema**, not only Milestone 3 | Argon2id + revocable opaque sessions; scoped PATs for the CLI; **workspace** is the isolation boundary with an owning user. Determines the workspace/owner columns and every scope predicate. Membership roles are set by ADRs 0015 and 0016 |
| Database identity, migrations, and data access | [0008](docs/decisions/0008-database-identity-and-migrations.md), [0011](docs/decisions/0011-data-access-layer.md) | **Accepted** | Milestone 2 schema | Internal `bigint` PK + public UUIDv7 `public_id`; SQLx and SQLx migrations (amended by 0012). The ORM choice now has an owning ADR (0011), which previously it did not |
| Durable job dispatch and recovery | [0002](docs/decisions/0002-durable-job-dispatch.md) | **Accepted** | **Milestone 2 schema** (outbox), enforced in Milestone 5 | PostgreSQL transactional outbox; at-least-once; idempotent; bounded retries; audited dead-letter re-drive. **Redis deferred and never required for correctness.** Freezes the outbox status vocabulary (`pending`, `claimed`, `delivered`, `dead_letter`) |
| Approval outcome transitions | [0010](docs/decisions/0010-approval-outcome-transitions.md) | **Accepted** | **Milestone 2 transition function** | `needs_approval → failed` added, with `terminal_reason` of `approval_rejected` or `approval_expired`. Previously a hard block; now unblocked |
| Deployment topology | [0004](docs/decisions/0004-deployment-topology.md) | **Accepted** | Local dev stack, health/readiness contract | Local-first + CI; separate API and worker processes; Docker Compose for the local database. No production target selected yet |
| MVP API contract | `docs/API_CONTRACTS.md` §4.1 | **Accepted** | Milestone 3 | `project_id` **removed**; no project entity or project-scoped endpoint in the MVP. Workspace tenancy supplies isolation |
| Health / readiness | `docs/API_CONTRACTS.md` §9.4 | **Accepted** | Milestone 4 | Public `/healthz` and `/readyz` outside `/api/v1`; readiness reports dependency failure honestly; `/metrics` internal or token-gated |
| Model provider strategy and spend controls | [0005](docs/decisions/0005-model-provider-strategy.md) | **Accepted** | Milestone 5 | Local models through Ollama only; hosted providers stay disabled. **Mock remains the default** |
| Data retention and privacy | [0006](docs/decisions/0006-data-retention-and-privacy.md) | **Accepted** | Before any content is stored | Windows accepted; no raw prompts or replies; erasure keeps the anonymised decision fact. `devflow-api prune` enforces the windows and `devflow-api erase` removes a user or a task; `SR-23` is partial |
| Tool execution sandbox | [0009](docs/decisions/0009-tool-execution-sandbox.md) | **Accepted** | Milestone 7 | One container per task, no network, approval for writes and commands. **Tool permissions stay server-enforced and absence of an allow rule stays denial** |

**Standing restrictions (ADRs 0005 and 0009):** mock inference is the default for tests and CI; hosted providers are disabled by default; secrets are never logged; tool permissions are server-enforced and absence of an allow rule means denial; **an expired approval permits no action.**

**Milestone 1 is unblocked.** Its prerequisites are all Accepted. Implementation tasks T2 onward additionally require the owner's explicit authorization to begin; see `.agent-state/CURRENT.md`.

## Milestone 1 — Repository and developer foundation
- [x] Audit tracked/untracked files, Git state, existing package managers, and tool instructions.
- [x] Confirm the API package location from `ARCHITECTURE.md`; the initial API was first created under the historical `services/api/` path and is now in `backend/`.
- [x] Port the API foundation to Rust (ADR 0012, 2026-12-18).
- [x] See the CI workflow pass on GitHub (2026-12-19, `dev` at `9ef5f7d`).
- [x] (Superseded by the port) Select Python 3.12 and `uv` for the API; Node 22 LTS and `npm` are the documented web choices.
- [x] (Superseded by the port) Establish pytest, Ruff, Pyright, Alembic, and API startup commands.
- [x] Add `.env.example` with placeholders only.
- [x] Relocate the backend Python project and provide root Docker Compose startup with explicit migrations (verified on this feature branch).
- Minimal CI added on 2026-12-18 (`.github/workflows/ci.yml`).
- The documentation validator ([`tools/validate-docs.ps1`](tools/validate-docs.ps1)) is a job in that workflow.

**Current status:** The Rust API, CLI, worker and agent graph are on `dev`. CI passed on GitHub on 2026-12-19 at `9ef5f7d` (all four jobs).

**Exit:** Reproducible setup and baseline checks.

## Milestone 2 — Core task domain
**Signed off 2026-12-21** by review against the tests on `dev` (runs: `.agent-state/ACTIVE-TASK.md`, SIGNOFF-001). Evidence: `backend/tests/task.rs`, `backend/tests/tasks_api.rs`, migrations `0003` onwards. The schema gaps were settled by ADR 0015 and the migrations.

- [x] Resolve the schema gaps listed in `docs/reviews/2026-12-18-architecture-gaps.md`.
- [x] Implement task model and explicit lifecycle transition function.
- [x] Add task attempts, transition history, timestamps, and stable error semantics.
- [x] Add unit tests for valid/invalid transitions, terminal states, cancellation, and retry semantics.
- [x] Select PostgreSQL schema and migration tooling.

**Exit:** Domain rules are test-covered and independent of web/CLI presentation.

## Milestone 3 — API contract and Rust CLI
**Signed off 2026-12-21** by review against the tests on `dev` (runs: `.agent-state/ACTIVE-TASK.md`, SIGNOFF-001). Evidence: `backend/tests/tasks_api.rs`, `cli/tests/cli.rs`. Sign-in and tokens are real, not stubs.

- [x] Implement task submission, read, cancellation, and approval API contracts as appropriate.
- [x] Submission persists task and dispatch intent, then returns `202 Accepted`.
- [x] Implement CLI commands through the API.
- [x] Add authentication/authorization stubs only if clearly marked; do not ship unprotected production endpoints.
- [x] **`ADR 0003` must be Accepted before this milestone starts**, not merely before deployment: the tenancy decision from Milestone 2 determines the authorization predicate on every endpoint here. A stub that returns a fixed principal is acceptable **only** in tests and local development, must be impossible to enable in a deployed configuration, and must be marked in code as a stub with a test asserting it cannot be reached when the real mechanism is configured. Milestone exit criteria must **not** be claimed on the strength of a stub.
- [x] Add API integration tests.

**Exit:** CLI can create/read a task using the same contract as the dashboard.

## Milestone 4 — Web and native app foundation
Partly started: the web app in `frontend/` (static export, served by the API) has sign-in, task list, new task, live task, approval, cancel, retry and access-token screens. It uses shadcn/ui parts (2026-12-21), with keyboard, focus, reduced-motion and 320 px browser tests. A Tauri shell with browser sign-in builds an unsigned Windows app (`frontend/src-tauri/`). No macOS, Android or iOS build, and no signing yet.

- Build the Next.js static-export app and configure shadcn/ui using `Design-system.md`.
- Add the Tauri 2 shell; build and smoke test on Windows 11 and macOS first, then Android and iOS.
- Add native sign-in and secure token storage (after the ADR 0012 proposal is approved).
- Set up signing and release builds per `docs/DEPLOYMENT.md`.
- Implement task list/detail and loading, empty, error, approval, and terminal states.
- Keep initial bundle and client state small.
- Add accessible keyboard, focus, reduced-motion, and responsive behavior tests.

**Exit:** Core flows work against the shared API contract on web and on each of the four platforms.

## Milestone 5 — Durable background execution and orchestration
**Signed off 2026-12-21** by review against the tests on `dev` (runs: `.agent-state/ACTIVE-TASK.md`, SIGNOFF-001). Evidence: `agent/tests/`, ADR 0002. Job thread count, lease, poll and backoff values are still **Proposed**.

- [x] Choose and document queue, transactional dispatch/outbox, retry, and recovery design.
- [x] Add worker lifecycle and bounded concurrency.
- [x] Implement minimal checkpointed stages: plan, execute placeholder/safe adapter, verify, report.
- [x] Add timeout, cancellation, idempotency, retry, failure, and restart tests.

**Exit:** API submission is decoupled from graph execution and worker recovery behavior is tested.

## Milestone 6 — SSE and human approval
**Signed off 2026-12-21** by review against the tests on `dev` (runs: `.agent-state/ACTIVE-TASK.md`, SIGNOFF-001). Evidence: `backend/tests/tasks_api.rs`, `cli/tests/cli.rs`, `frontend/lib/follow.test.ts`, `frontend/e2e/`. Progress is the current stage, with no percentage.

- [x] Publish task progress and lifecycle events.
- [x] Add event IDs, reconnect behavior, snapshot reconciliation, and authorization.
- [x] Implement approval pause/resume and cancellation semantics.

**Exit:** Dashboard and CLI can observe progress and recover current state after reconnect.

## Milestone 7 — Tool gateway and MCP
**Signed off 2026-12-21** by the owner. No real-model MCP task had completed verification at sign-off. Later that day two of six did with the right answer; reliability is low ([measurements](docs/PERFORMANCE.md)).

Built: a tool gateway, three sandbox tools run by a separate runner, approval before writes and commands, and tool audit events (ADR 0009). Since 2026-12-21, MCP tools of operator-listed stdio servers, each call in its own locked-down container and approved ([design](docs/superpowers/specs/2026-12-21-mcp-design.md)).

- Add explicit tool registry/allowlist and adapter contract.
- Validate inputs and outputs; bound time, output size, concurrency, and permissions.
- Add sandboxed execution, audit events, and approval gates.
- Test denied-by-default behavior.

**Exit:** Tool execution is governed and auditable.

## Milestone 8 — Context/RAG and evaluation
**Signed off 2026-12-21** by the owner.

- Add retrieval only after source provenance, access filtering, freshness, and deletion behavior are defined.
- Evaluate retrieved context and agent outcomes against repeatable datasets.
- Track quality, latency, cost, and failure modes.

Built on 2026-12-21: full-text search over uploaded text files, offered to the agent as `search_files` ([design](docs/superpowers/specs/2026-12-21-retrieval-design.md)). The repeatable set in `agent/tests/test_files.py` checks that each of 8 questions finds its file in the top 5 and prints the slowest search (16 ms locally). Later the same day, 22 whole tasks with two local models measured answer quality, time and tokens (`tools/measure_quality.py`, [measurements](docs/PERFORMANCE.md)).

**Exit:** Evaluation results are reproducible and documented.

## Milestone 9 — Performance and hardening
**Signed off 2026-12-21** by the owner, with no independent review and no backup restore test. A restore drill was run afterwards (`tools/restore-drill.sh`), and an agent with no part in the work reviewed security and recovery ([results](docs/superpowers/specs/2026-12-21-independent-review.md)); no person outside the project has.

On 2026-12-21: API, worker, recovery, model timing and web measurements are in `docs/PERFORMANCE.md`. Tool latency and a security and recovery review by the author followed the same day ([review](docs/superpowers/specs/2026-12-21-hardening-review.md)). Not done: an independent review.

- Benchmark API p50/p95/p99 under documented load.
- Measure queue wait, worker throughput, DB pool utilization, LLM/tool timing, and failure recovery.
- Measure frontend INP/LCP and representative interaction frame rate.
- Optimize based on profiling; do not use performance claims without results.
- Review secrets, authorization, tenant isolation, sandbox, retention, and operational recovery.

**Exit:** Measured performance and reliability results with documented limitations.
