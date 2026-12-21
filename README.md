# DevFlow AI

DevFlow AI is a controlled agentic software-engineering platform for coordinating coding agents through task workflows, repository context, policy-governed tools, human approval, and automated verification.

## MVP direction
- **Apps:** one Next.js (static export) + React + shadcn/ui interface for the web and, through Tauri 2, Windows 11, macOS, Android, and iOS.
- **API:** Rust with Axum, Tokio, and SQLx.
- **Orchestration:** a checkpointed LangGraph graph in a separate Python worker. Today: a LangGraph graph and a worker in `agent/` with a mock adapter; the worker reads and writes PostgreSQL directly.
- **CLI:** Rust client using the same HTTP API.
- **Durable state:** PostgreSQL.
- **Redis:** only for justified queue coordination, caching, rate limiting, or ephemeral coordination.
- **Progress:** Server-Sent Events (SSE).

The API should accept a task, persist task/dispatch intent, and return `202 Accepted` with a task ID. The background worker runs the longer agent workflow. Do not hold task-submission requests open while waiting for LLMs or tools.

## Accounts
After `devflow-api migrate`, create a sign-in with `devflow-api create-user NAME` and type the password on standard input.

## Retention
`devflow-api prune` prints what the retention windows would delete; `devflow-api prune --apply` deletes it. Nothing runs it on a schedule. Under Compose, `compose.yaml` passes through any `DEVFLOW_RETAIN_*_DAYS` set in `.env`. The windows and what each one deletes are in [`docs/DATABASE.md`](docs/DATABASE.md) § 9.6.

`devflow-api erase user NAME` or `devflow-api erase task ID` prints what an erasure would remove; add `--apply` to remove it. It cannot be undone, and backups are not changed.

## Contributing setup
Once per clone, run `git config core.hooksPath .githooks` so a commit stops when `tools/validate-docs.ps1` fails.

## Current implementation status
The backend contains the initial Rust (Axum) service, PostgreSQL connectivity, migrations for core tasks and sign-in, session sign-in, personal access tokens, task submit, read, list, cancel, retry and approval endpoints, and automated checks. Docker Compose starts PostgreSQL, the backend and the worker; the database migration remains an explicit step. The `frontend/` directory holds the web app (sign-in, tasks, approval, access tokens), which the API serves when `DEVFLOW_WEB_DIR` is set; a Windows desktop app is in `frontend/src-tauri/`. `agent/` holds a LangGraph graph and a worker that runs accepted tasks on several job threads with a mock model by default, or a local model through Ollama, which can use three sandbox tools when the runner is running. A prompt that starts with `[approval]` adds a gated step with no side effect, to try `devflow approve`. A `devflow` CLI and the SSE task event stream exist; the stream carries stored events only, with no progress events. A manual `devflow-api prune` deletes data past its retention window. The CI workflow passed on GitHub on 2026-12-19 at `9ef5f7d` (all four jobs). API reads and submission were load tested once on one local machine ([`docs/PERFORMANCE.md`](docs/PERFORMANCE.md)); no other target has been measured. Verified repository facts are recorded in [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) § 2 and [`.agent-state/CURRENT.md`](.agent-state/CURRENT.md).

## Source-of-truth documents
Start with [`PROJECT_CONTEXT.md`](PROJECT_CONTEXT.md) — the master briefing, verified repository state, and navigation hub. [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) is authoritative for *which document governs which subject* and for the change-management protocol.

Product and behaviour:
- [`PRD.md`](PRD.md) — product scope, requirements, non-goals, acceptance criteria.
- [`SPEC.md`](SPEC.md) — task lifecycle, transitions, and initial API contract.
- [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md) — HTTP conventions, error model, endpoints, SSE protocol.

Architecture and runtime:
- [`ARCHITECTURE.md`](ARCHITECTURE.md) — component boundaries, data flow, performance, reliability.
- [`docs/AGENT_RUNTIME.md`](docs/AGENT_RUNTIME.md) — agent adapters, workflow stages, execution bounds, failure handling.
- [`docs/DATABASE.md`](docs/DATABASE.md) — data model, migrations, indexing, retention.

Security and quality:
- [`docs/SECURITY.md`](docs/SECURITY.md) — security baseline and review checklist.
- [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) — assets, trust boundaries, STRIDE and AI-specific threats, security requirements, test plan.
- [`docs/TESTING.md`](docs/TESTING.md) — test strategy.
- [`docs/PERFORMANCE.md`](docs/PERFORMANCE.md) — authoritative performance budgets and benchmark protocol.
- [`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md) — future server deployment requirements; no production deployment is configured.
- [`docs/REQUIREMENTS_TRACEABILITY.md`](docs/REQUIREMENTS_TRACEABILITY.md) — requirement → component → test → evidence mapping.

Process and state:
- [`AGENTS.md`](AGENTS.md) — coding-agent workflow and safety rules; the single universal entry point for all agents, including a cross-agent support matrix.
- [`GEMINI.md`](GEMINI.md) — Gemini CLI adapter (delegates to `AGENTS.md`).
- [`CODE_STYLE.md`](CODE_STYLE.md) — engineering conventions.
- [`Design-system.md`](Design-system.md) — UI tokens, shadcn/ui, accessibility and motion guidance.
- [`PLAN.md`](PLAN.md) — milestone sequence and exit criteria.
- [`docs/decisions/`](docs/decisions/README.md) - architecture decision records; 9 accepted, 3 proposed.
- [`.agent-state/CURRENT.md`](.agent-state/CURRENT.md) — verified current state.
- [`.agent-state/ACTIVE-TASK.md`](.agent-state/ACTIVE-TASK.md) — active task and acceptance criteria.

## Local development

Docker Compose is the primary local startup interface. Install Docker Desktop, then create the local environment file once:

```powershell
if (-not (Test-Path .env)) { Copy-Item .env.example .env }
docker compose up --build -d
docker compose ps
docker compose run --rm admin devflow-api migrate
docker compose logs -f backend worker
# Run after exiting the log view, when you want to stop the services:
docker compose down
```

`docker compose down` keeps the `devflow-postgres` volume. Do not add `-v` when stopping local services. PostgreSQL and the API are published on localhost only; the worker publishes no port. The backend and the worker reach PostgreSQL by the Compose service name `postgres`, as the limited roles `devflow_api` and `devflow_worker`, with the password in `PGPASSWORD` rather than the URL. Only the `admin` service, started on request, holds the database owner's password; run `migrate`, `create-user`, `prune` and `erase` through it. `migrate` also sets the two roles' passwords from `DEVFLOW_API_DB_PASSWORD` and `DEVFLOW_WORKER_DB_PASSWORD`, so an existing `.env` needs those two lines. A worker started before the migration logs that it is waiting and retries every 2 seconds. Apply the migration before expecting `/readyz` to return `200`. `/healthz` checks process liveness, `/readyz` checks database connectivity and the current migration head.

`start-dev.bat` can start Compose from File Explorer and creates `.env` from development-only placeholders when missing. It does not apply migrations; run the migration command above in PowerShell. To run backend checks without a container, use a current stable Rust toolchain from `backend/`:

```powershell
Set-Location backend
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo fmt --check
cargo run
```

The PostgreSQL integration test only accepts a local, non-production database named with the `_test` suffix and refuses a non-empty database. It never drops or recreates databases. Run `cargo test --test migrations -- --ignored` only after providing a dedicated disposable test database as `DEVFLOW_DATABASE_URL`.

Run `powershell -File tools/validate-docs.ps1` after Markdown changes. It validates documentation consistency, not application behavior; see [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) § 7.

### Command line client

The `devflow` command in `cli/` uses the same API. Build it with `cargo build --release` in `cli/`. It reads `DEVFLOW_API_URL` (default `http://127.0.0.1:8000`; plain `http` only to a loopback host) and `DEVFLOW_TOKEN`, and reads only the files that `upload` and `submit --check` name.

```powershell
$env:DEVFLOW_TOKEN = devflow login alice --scope write --days 30   # asks for the password
devflow submit "Add a health check" [--check check.py] [--key KEY]
devflow list
devflow get TASK_ID
devflow watch TASK_ID                                  # one JSON event per line; exits 0 when the task ends
devflow cancel TASK_ID [--reason TEXT]
devflow retry TASK_ID [--key KEY]                      # a failed task, as a new task
devflow approve TASK_ID APPROVAL_ID [--reason TEXT]   # or reject
devflow revoke TOKEN_ID
devflow files                                          # the workspace's uploaded files
devflow upload PATH [--name NAME]                      # a UTF-8 text file up to 1 MiB, searchable by tasks
devflow remove-file FILE_ID
```

A task counts as verified only when you give it a check: Python that runs in the task's sandbox after the agent answers, with the answer in the variable `answer`, and exits without an error (for example `assert "300" in answer`). It needs the sandbox runner. Without a check, or without the runner, the task completes as "not checked".

`login` prints the token once, on standard output; its ID and expiry go to standard error. A failed `submit` names its `Idempotency-Key`; retry with `--key` to avoid a duplicate task.

### Worker

The worker in `agent/` runs accepted tasks with the mock model unless `DEVFLOW_MODEL_PROVIDER=ollama` and `DEVFLOW_OLLAMA_MODEL` name a model you have pulled with [Ollama](https://ollama.com) on this machine. Only a local server is accepted; inside Compose the worker reaches it at `host.docker.internal`.

Sandbox tools (ADR 0009) let a task write files and run its own Python in a throwaway container with no network; every write and run waits for your approval. Set `DEVFLOW_RUNNER_TOKEN` to 32 or more random characters, start the runner on this machine from `agent/` with `uv run python -m devflow_agent.runner`, and give the worker the same token and `DEVFLOW_RUNNER_URL` (`http://127.0.0.1:8799`, or `http://host.docker.internal:8799` inside Compose). Pull the image once with `docker pull` and the reference in `agent/devflow_agent/runner.py`. To offer MCP tools as well, set `DEVFLOW_MCP_CONFIG` on the runner to a JSON file in the form the [design](docs/superpowers/specs/2026-12-21-mcp-design.md) shows: each server runs from an image pinned by digest that is already present, with no network, files or secrets, and every call waits for your approval. Restart the runner and the worker after changing the file. Compose runs it as the `worker` service, built from `agent/Dockerfile`. A workspace's uploaded text files (web Files page or `devflow upload`) are searchable by its tasks through a read-only `search_files` tool, with or without the runner. To run it outside Compose instead, after the migration, run it from `agent/` with the same database URL as the API, and stop it with Ctrl+C:

```powershell
Set-Location agent
uv sync --locked
$env:DEVFLOW_DATABASE_URL = "postgres://USER:PASSWORD@127.0.0.1:5432/devflow"
uv run python -m devflow_agent.worker
```

Its tests need a migrated local database whose name ends in `_test` (`uv run pytest -rs`).

## Repository layout

- `backend/` — Cargo package and lockfile, tests, SQL migrations, and backend image.
- `cli/` — Cargo package for the `devflow` command line client.
- `frontend/` — the Next.js web app (npm): sign-in, task list, new task, live task page with approval, and access tokens; `frontend/src-tauri/` holds the Windows app: `npx tauri build` in `frontend/` writes an unsigned `src-tauri/target/release/devflow-desktop.exe`. It asks for the server address and signs in through your browser. See [`frontend/README.md`](frontend/README.md).
- `docs/` — shared specifications, decisions, testing, security, and deployment guidance.
- `compose.yaml` — root local development services; `.env.example` — root development placeholders.

For future Linux/VPS deployment requirements and current limitations, see [`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md). The current Compose setup is for local development and is not production-ready.
## Engineering priorities
1. Reliable task domain and explicit lifecycle.
2. Low-latency task API and shared API contract.
3. CLI and dashboard core flows.
4. Durable worker execution and orchestration.
5. SSE, approval, cancellation, and recovery.
6. Governed tools/MCP.
7. Retrieval, evaluation, performance and security hardening.
