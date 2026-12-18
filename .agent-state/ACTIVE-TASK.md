# Active Task

**Task ID:** CLI-001
**Status:** Implemented and checked locally; merged into `dev` at the owner's request, not pushed.
**Branch/base:** `feature/cli` from `dev` at `1353ed6`.
**Objective:** A `devflow` command line client over the public API (plan: `docs/superpowers/plans/2026-12-19-cli.md`; owner decision 2026-12-19: the token comes only from `DEVFLOW_TOKEN`).
**Scope exclusions:** SSE and following progress, token listing, commit, merge, push.

## Verification on 2026-12-19
- Tests written first, against a stub binary: `cargo test -- --include-ignored` in `cli/` failed both unit tests and stopped there; `cargo test --test cli -- --include-ignored` hung because the redirect test waited for a connection the stub never made, and was stopped after 10 minutes; with that wait removed, it failed 4 of 4.
- After the implementation, `cargo test --locked -- --include-ignored` in `cli/` against a throwaway PostgreSQL 17 container: 6 passed, 0 failed.
- `cargo fmt --check`: clean. `cargo clippy --all-targets --locked -- -D warnings`: clean.
- `cargo tree -e normal` in `cli/`: no `dotenvy` and no `devflow-api`; the backend is a dev-dependency only.
- Smoke run: a scratch database, `cargo run -- migrate` and `create-user` in `backend/`, `serve` on port 58100, then `devflow login`, `submit` and `list` with the built binary: all exited 0; the server was stopped and the scratch database dropped.
- `powershell -File tools/validate-docs.ps1`: `RESULT: PASS`.
- Not run: the new CI `cli` job on GitHub, Compose, agent tests, backend tests.

## Previous task
API-ACCESS-TOKENS-001 is merged into `dev`.

## Handoff
Next slices: SSE and the worker. `devflow` has no `follow` command until SSE exists.
