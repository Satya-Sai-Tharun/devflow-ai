# Active Task

**Task ID:** RUST-PORT-001
**Status:** Implemented and locally checked; uncommitted, awaiting owner review.
**Branch/base:** `feature/rust-backend` from `dev` at `fa80f94`.
**Objective:** Move the API foundation from Python to Rust, record the Tauri client direction, and update the documentation (ADR 0012).
**Scope exclusions:** App scaffold, task domain, authentication, worker, production resources, deployment.

## Verification on 2026-12-18
- `cargo test`: 8 passed. `cargo test --test migrations -- --ignored` against a temporary PostgreSQL 17 container: passed.
- `cargo clippy --all-targets -- -D warnings`: clean.
- Docker Compose image build, explicit migration, `/healthz` and `/readyz` returned 200; the stack and its volume were removed.
- Not run: CI on GitHub, load test, any Tauri build.

## Handoff
Open owner decisions are in [`../docs/reviews/2026-12-18-architecture-gaps.md`](../docs/reviews/2026-12-18-architecture-gaps.md). Existing local databases migrated by Alembic keep an unused `alembic_version` table; the baseline was empty, so no data is affected. An existing `.env` needs `postgres://` in place of `postgresql+asyncpg://`.
