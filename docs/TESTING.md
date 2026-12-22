# Testing Strategy

## Principles
- Test domain invariants independently from infrastructure.
- Prefer deterministic tests with fake model/tool adapters.
- Run the relevant checks for every change and report exact commands/results.
- Performance targets remain unverified until benchmark output is recorded with environment and load details.

The Cargo package and tests live in `backend/`. From that directory run `cargo test` for tests that need no database. Database tests are ignored by default; run them with `cargo test -- --include-ignored` after setting both:

- `DEVFLOW_DATABASE_URL`: an empty, local database whose name ends in `_test`, used by `tests/migrations.rs`.
- `DATABASE_URL`: a different database on a local server, with a role that may create databases; `tests/tasks_api.rs` makes one per test.

The CLI lives in `cli/`. Run the same `cargo test -- --include-ignored` there with `DATABASE_URL` set as above; `tests/cli.rs` runs the built `devflow` binary against the backend router on an ephemeral port.

The agent graph lives in `agent/`. From that directory run `uv sync --locked`, `uv run pytest`, `uv run ruff format --check .`, `uv run ruff check .` and `uv run pyright`. They cover the approval path: incomplete decisions, decisions for another action, and expiry.

The PostgreSQL checkpoint tests in `agent/tests/test_postgres.py` are skipped unless `DEVFLOW_DATABASE_URL` names a local database ending in `_test` that `devflow-api migrate` has already migrated. CI applies `0002_langgraph_checkpoints.sql` before running them.

## Unit tests
- Task lifecycle: valid and invalid transitions, terminal states, blocked tasks, cancellation, approval, retry/attempt semantics.
- Domain and policy: authorization decisions, tool allowlists, argument validation, timeout mapping, output limits.
- Event contracts: serialization, event IDs, state snapshot consistency.
- Frontend utilities: API error handling, state mapping, progress batching.

## API integration tests
- Task submission returns `202` and a stable task identifier after durable acceptance.
- Invalid payloads and unauthorized requests are rejected with stable error contracts.
- Task access and SSE streams enforce ownership.
- Queue/dispatch failure does not leave a falsely accepted task without recoverable dispatch intent.
- Cancellation distinguishes request acceptance from confirmed cancellation.
- Approval is accepted only when the task is awaiting the decision.
- SSE reconnects can recover the current task state.

## Worker and orchestrator integration tests
- Successful completion and verification.
- Tool/model failure, timeout, retry exhaustion, cancellation, and blocked state.
- Approval pause and resume.
- Duplicate delivery/idempotency.
- Worker restart and checkpoint/recovery behavior.
- Bounded concurrency and graceful shutdown.
- Use fake adapters in normal CI; live-provider tests should be opt-in and separately labeled.

## Frontend tests
- Task creation and detail view.
- Loading, empty, success, error, blocked, approval, cancelled, and reconnecting states.
- Keyboard navigation, focus handling, accessible names, responsive layout, reduced motion.
- On each shipped platform: safe areas, system back, app resume and reconnect, secure token storage, deep links.
- SSE reconnect and state reconciliation.
- Avoid tests that depend on arbitrary fixed delays when event/state assertions are possible.

**Run today** in `frontend/`: `npm run lint`, `npm test`, `npm run build`, `npm run typecheck` (which first fails if `lib/api-types.ts` no longer matches [`openapi.json`](openapi.json); regenerate with `npm run types`), then `npm run e2e -- --trace off`, which drives the built app served by the API in Chromium, with PostgreSQL and the Python worker ([`frontend/README.md`](../frontend/README.md)). Each browser test also fails on a page error, a Content Security Policy message or a missing exported file. CI runs them in the `web` job. No automated accessibility checker is used.

## Performance tests
Record OS/runtime versions, hardware, dependency versions, dataset, concurrency, duration, warm/cold conditions, and exact command.

Measure separately:
- API server latency p50/p95/p99.
- Database-backed read latency.
- Task submission latency.
- Queue wait time.
- LLM and tool latency.
- End-to-end task duration.
- Worker throughput and failure rate.
- Database pool saturation and event-loop blocking.
- Frontend LCP, INP, bundle size, and representative animation/frame behavior.

Initial budgets:
- Lightweight/cached reads p95 < 100 ms.
- Database-backed reads p95 < 200 ms.
- Task submission p95 < 200 ms.
- INP ≤ 200 ms; LCP ≤ 2.5 s.
- Aim for 60 FPS on representative hardware.

Do not combine LLM wait time with API server latency when assessing the submission endpoint.

## Quality gates and tooling

**Tooling decided by the project owner on 2026-10-13** ([`decisions/0007`](decisions/0007-runtime-and-package-managers.md)), amended on 2026-12-18 by [`decisions/0012`](decisions/0012-rust-backend-and-tauri-clients.md). This list is binding; do not introduce a second tool for the same purpose without recording the reason.

| Concern | Tool | Notes |
|---|---|---|
| Rust tests | **`cargo test`** | Deterministic; the default suite makes no network calls |
| Rust lint + format | **Clippy**, **rustfmt** | Warnings are errors in CI |
| TypeScript lint | **ESLint** | Shared config across the monorepo |
| TypeScript type checking | **`tsc --noEmit`** | Strict mode |
| Frontend unit/component tests | **Vitest** | **Not** Jest |
| Browser end-to-end tests | **Playwright** | Only where a browser flow genuinely needs it |
| API testing | `tower::ServiceExt::oneshot` | In-process where possible |
| Performance | Not yet chosen | **Proposed**: k6 in a container, used for one local measurement (`tools/loadtest.js`, [`PERFORMANCE.md`](PERFORMANCE.md)). Not a CI step |

**Do not install every candidate automatically.** Install only the tools above, and record in `CODE_STYLE.md` the commands they run so local and CI invocations match.

**Security scans** (the `security` CI job): gitleaks over the whole history, `cargo audit` on the three Rust lockfiles and `npm audit` on the web lockfile. **Proposed** failure rule: any secret found, any Rust vulnerability advisory, or an npm advisory rated high or critical; unmaintained Rust crates are reported only. The Python lockfile is not audited.

**Still open:** the performance/load-testing tool is the only open item in this list. k6 is **Proposed**; adopting it, and any performance gate, is a Milestone 9 decision.
