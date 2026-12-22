# 0012. Rust backend and Tauri clients

- **Status:** **Accepted**; its web, mobile and HTTP API parts are superseded by [0017](0017-open-source-local-first-desktop.md), 2026-12-22
- **Date:** 2026-12-18
- **Deciders:** project owner
- **Related requirements:** PR-001 to PR-012
- **Related documents:** `ARCHITECTURE.md`, `docs/AGENT_RUNTIME.md`, ADRs 0001, 0003, 0007, 0008, 0011

> **Owner decision (2026-12-18):** The backend, API, worker and CLI are written in **Rust**. The user interface is **Next.js + React + shadcn/ui**, packaged with **Tauri 2** for Windows 11, macOS, Android and iOS. The **web** build is kept. The reasons given are speed and the lowest practical server running cost.

> **Owner decisions (2026-12-19):**
> - Native sign-in follows the bearer-token proposal below: tokens in the OS keychain, issued by a sign-in that ends in a short-lived one-time code. Its design is reviewed before it is built.
> - Windows first. macOS, Android and iOS only after Windows works.
>
> **Owner decisions (2026-12-20):** the sign-in opens the system browser and returns a one-time code on `127.0.0.1` with PKCE; the app asks for the server address; its token has `write` scope for 30 days. Design: [`superpowers/specs/2026-12-20-desktop-app-design.md`](https://github.com/Satya-Sai-Tharun/devflow-ai/blob/v0.2.0/docs/superpowers/specs/2026-12-20-desktop-app-design.md). The Windows app is built in `frontend/src-tauri/`; nothing is signed or released, and no other platform is built.

## Context

The repository held a small Python API foundation (health, readiness, one empty migration) and no frontend, worker or product schema. Changing language now costs little.

## Decision

| Concern | Choice | Replaces |
|---|---|---|
| HTTP API | Axum on Tokio | FastAPI, Uvicorn |
| Database access and migrations | SQLx with plain SQL migrations embedded in the binary | SQLAlchemy, asyncpg, Alembic |
| Configuration and logging | environment plus `.env`; `tracing` | Pydantic Settings, `logging` |
| Agent orchestration | a state machine in the worker, with each step checkpointed as a PostgreSQL row | LangGraph |
| CLI | Rust (`clap` is the proposed parser) | Python CLI |
| Tooling | `cargo test`, `cargo clippy`, `cargo fmt` | pytest, Ruff, Pyright, uv |
| UI | Next.js static export (`output: 'export'`) with shadcn/ui, used by both web and Tauri | Next.js with a Node server |

"All code in Rust" applies to the backend, worker, CLI and the native shell. The UI layer stays TypeScript, as the owner chose.

The server does not run on phones or in the desktop app. Every client talks to the hosted API.

## Consequences

**Positive.** One small static binary per service. The Milestone 1 API container used about 4 MiB of memory when idle (`docker stats --no-stream`, Docker 29.6.2 on Windows 11, one local Compose stack, 2026-12-18; not a load benchmark, and the Python build was not measured for comparison). Compile-time types across API, worker and CLI.

**Negative.**
- LangGraph has no official Rust version. Checkpointing, resume, retries and approval pause become code we own and must test.
- Model providers may have no official Rust SDK (Anthropic has none), so the provider adapter calls the HTTP API.
- Model tokens are likely to dominate running cost. A faster server does not reduce them; see the cost controls in `docs/AGENT_RUNTIME.md`.
- A static export has no server-side rendering, request-time route handlers, middleware or server actions. Dynamic task pages use client-side routing with a query parameter.
- Tauri renders in the system web view, so layout and performance must be checked on each platform.
- iOS builds need macOS with Xcode and an Apple developer account. Android needs the Android SDK and NDK. Store signing and review are new work.

## Amendments to earlier records

- **0001:** language and framework choices are replaced by the table above. Interface boundaries (shared API, no business logic in clients, asynchronous submission) still apply.
- **0007:** `cargo` replaces `uv`. Node 22 LTS still applies to the UI; its package manager became `npm` on 2026-12-19.
- **0008 and 0011:** identity rules (`bigint` plus public UUIDv7), one transaction per unit of work, explicit loading and bounded pools still apply. The Alembic and SQLAlchemy mechanics do not.
- **0003:** unchanged for the web. **Proposed, not yet approved:** native and CLI clients use scoped, revocable bearer tokens kept in the operating system keychain or keystore, issued by a sign-in that ends in a short-lived one-time code. Native clients send requests from the Rust side, so the API needs no cross-origin cookie support.

- **CLI, owner decision 2026-12-19:** the CLI takes its token only from the `DEVFLOW_TOKEN` environment variable and writes no file. This replaces, for the CLI only, the proposed keychain storage above. Arguments are parsed with the standard library, not `clap`. Native clients are unaffected.

## Alternatives considered

- **Rust UI (Dioxus or Slint).** Rejected by the owner: it drops shadcn/ui and the existing design system.
- **Keep the Python backend and add only a Tauri shell.** Rejected by the owner: running cost and speed.

## Verification

- `cargo test` and the ignored PostgreSQL migration test pass.
- The container becomes healthy and `/readyz` returns 200 after `devflow-api migrate`.
- Not yet done: any load test, and any Tauri build on any platform.
