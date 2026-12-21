# Current Project State

**Last verified base:** 2026-12-19, `dev` at `9640bd7` (equal to `origin/dev`; CI passed there, run 50448050030). Everything merged into `dev` since then, through the Windows desktop app, was on `origin/dev` by 2026-12-21; CI passed there.
**Product direction:** Owner-approved, including the 2026-12-18 move to Rust and Tauri (ADR 0012) and Python LangGraph orchestration (ADR 0013).
**Active milestone:** Milestone 1. CI passed on GitHub on 2026-12-19 at `9ef5f7d` (all four jobs).
**Implementation status:** Rust API with health, session sign-in, personal access tokens, task submit, read, list, cancel and approval, and a task event stream; core tables; lifecycle function. A `devflow` CLI in `cli/`, with `watch`. No app. `agent/` holds a LangGraph graph with a mock adapter, and a worker that runs accepted tasks through it. Since 2026-12-19 an Ollama adapter can replace the mock (ADR 0005), and a completed task then keeps a final answer. With `agent/devflow_agent/runner.py` running, such a task can write and run files in a container after approval (ADR 0009). `frontend/src-tauri/` builds an unsigned Windows app that signs in through the browser (ADR 0012).

**Commit hashes:** `dev` was rewritten on 2026-12-21 to remove co-author trailers from commit messages (file contents unchanged), and hashes in the documents were updated to match. CI runs from before that date show the earlier hashes on GitHub.

### How the verification commit is checked

`tools/validate-docs.ps1` verifies that the commit named below is a **real commit and an ancestor of current `HEAD`**. It deliberately does not require exact equality with `HEAD`: a document does not become false merely because a later commit exists, and an equality check would fail after every commit and train readers to ignore it. The check still fails if the recorded commit is unknown to the repository or has left `HEAD`'s history through a rewrite, reset, or rebase — both of which genuinely invalidate the verification.

When more than one commit has landed since the recorded commit, re-run `git rev-parse HEAD`, compare, and update this file if the repository facts below changed.

---

## Verified repository facts

| Fact | Verified value |
|---|---|
| Branch | `dev` |
| Verification commit | `e1f8f0a` (ancestor of current HEAD; checked by the documentation validator) |
| Application source | `backend/src/`, `agent/devflow_agent/` |
| Migrations | `backend/migrations/0001` to `0013` |
| Dependency manifests | `backend/Cargo.toml`, `backend/Cargo.lock`, `cli/Cargo.toml`, `cli/Cargo.lock`, `agent/uv.lock`, `frontend/package-lock.json` |
| Tests | 8 tests in `backend/tests/api.rs`; 2 lifecycle tests in `backend/tests/task.rs`; 38 database API tests in `backend/tests/tasks_api.rs` and 4 retention tests in `backend/tests/retention.rs`; 1 unit test in `backend/src/events.rs`; 2 write-deadline tests in `backend/tests/listener.rs`; 1 log test in `backend/tests/logging.rs`; 1 PostgreSQL migration test, ignored by default; 3 unit tests in `cli/src/main.rs` and 6 in `cli/tests/cli.rs`, 1 of them needing PostgreSQL; 59 tests in `agent/tests/`, 35 of them needing PostgreSQL |
| Local checks, 2026-12-18 | Run locally on the branch before commit with `cargo test`, `cargo clippy`, the migration test on PostgreSQL 17, and a Compose smoke test; agent: `uv run pytest`, Ruff and Pyright; see `ACTIVE-TASK.md` for results |
| Web app, 2026-12-19 | Merged into local `dev` at `cca9070`, not pushed: backend, CLI, agent and web tests, and a Compose run of the whole stack; see `ACTIVE-TASK.md` |
| CI/CD workflows | `.github/workflows/ci.yml`; passed on GitHub on 2026-12-19 at `9ef5f7d` (all four jobs) |
| Deployment | Planning guidance only; no production target |
| Documentation validator | `tools/validate-docs.ps1`; run after documentation edits |
| CLI checks, 2026-12-19 | On `feature/cli`: in `cli/`, `cargo test --locked -- --include-ignored` (2 unit, 4 binary tests, 1 of them on PostgreSQL 17), `cargo fmt --check`, `cargo clippy`; a smoke run of the real binaries; documentation validator; see `ACTIVE-TASK.md` |
| Event stream checks, 2026-12-19 | On `feature/task-events`: in `backend/` and `cli/`, `cargo test -- --include-ignored` on PostgreSQL 17, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`; documentation validator; see `ACTIVE-TASK.md` |
| Worker checks, 2026-12-19 | On `feature/worker`: in `agent/`, `uv run pytest -rs` on PostgreSQL 17 with every migration applied (45 passed, 0 skipped), Ruff, Pyright; an end-to-end run of the API, worker and CLI; documentation validator; see `ACTIVE-TASK.md` |
| Worker follow-up checks, 2026-12-19 | On `feature/worker`, before commit: `backend/` and `cli/` `cargo test -- --include-ignored` on PostgreSQL 17, `cargo fmt --check`, `cargo clippy`; `agent/` `uv run pytest -rs` (49 passed), Ruff, Pyright; a Compose run of PostgreSQL, backend and worker; documentation validator; see `ACTIVE-TASK.md` |
| Retention checks, 2026-12-19 | On `feature/retention`, before commit: in `backend/` and `cli/`, `cargo test -- --include-ignored` on PostgreSQL 17, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`; a dry and an applied `devflow-api prune` on a scratch database; documentation validator; see `ACTIVE-TASK.md` |
| Worker concurrency checks, 2026-12-19 | On `feature/worker-concurrency`, before commit: in `agent/`, `uv run pytest -q` on PostgreSQL 17 with every migration applied (53 passed), Ruff, Pyright; documentation validator; see `ACTIVE-TASK.md` |
| Stream completion checks, 2026-12-19 | On `feature/stream-completion`, before commit: in `backend/` and `cli/`, `cargo test -- --include-ignored` on PostgreSQL 17, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`; documentation validator; see `ACTIVE-TASK.md` |
| Pending-work batch, 2026-12-19 | Merged into `dev` at `e1f8f0a`, not pushed; local load test in `docs/PERFORMANCE.md`; Compose run of the threaded worker; see `ACTIVE-TASK.md` |
| Local checks, 2026-12-19 | On `feature/access-tokens`: `cargo test -- --include-ignored`, `cargo fmt --check`, `cargo clippy`, documentation validator; see `ACTIVE-TASK.md` |

### ADR approval status at this commit

All sixteen ADRs, `0001`–`0016`, are **Accepted**; `0005` and `0009` since 2026-12-20. See `docs/decisions/README.md`.
