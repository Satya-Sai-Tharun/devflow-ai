# Personal Access Tokens Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:test-driven-development. Do not commit, merge or push.

**Goal:** Scoped, revocable personal access tokens for the API (ADR 0003, ADR 0016). The Rust CLI is a later slice.

**Architecture:** One new table and module. All scope enforcement lives in the `Principal` extractor, so new routes are denied to read tokens by default.

**Tech Stack:** Rust, Axum 0.8, SQLx 0.9, PostgreSQL 17. No new dependency.

**Spec:** `docs/decisions/0016-accounts-sessions-and-roles.md`

## Global Constraints

- Owner decision 2026-12-19: scopes are `read` and `write`; `write` includes `read`. Tokens live at most 90 days.
- Deny by default. A token never exceeds its user's role. Another workspace's task stays `404`.
- Secrets are never logged; the token is shown once and stored only as a SHA-256 hash.
- Errors use the envelope in `docs/API_CONTRACTS.md` § 3.

## Review Focus

- `Authorization` present but bad, expired or revoked: `401`, never a fall back to the cookie.
- A read token on any method other than `GET` or `HEAD`: `403`.
- A token creating or listing tokens: `403`, so it cannot renew itself past 90 days.
- A disabled user's token: `401`.
- Another user revoking a token by ID: `404`.

### Task 1: Token storage, authentication and management

**Files:** Create `backend/migrations/0006_access_tokens.sql`; modify `backend/src/auth.rs` (or a new `backend/src/tokens.rs`), `backend/src/http.rs`, `backend/tests/tasks_api.rs`, `backend/tests/migrations.rs` if it needs it.

**Interfaces:**
- Table `personal_access_tokens`: `public_id uuid UNIQUE`, `user_id` FK cascade, `name` (1 to 100 characters), `token_hash bytea UNIQUE`, `scope CHECK IN ('read','write')`, `created_at`, `expires_at NOT NULL` with a CHECK of at most 90 days after `created_at`, `last_used_at`, `revoked_at`.
- Token text: `dfp_` + 64 hex characters, sent as `Authorization: Bearer <token>`.
- `POST /api/v1/tokens` `{"name","scope","expires_in_days"}` (days 1 to 90, default 30) returns `201` with `token_id` (`token_<32 hex>`), `token`, `name`, `scope`, `expires_at`, and `Cache-Control: no-store`. Session only.
- `GET /api/v1/tokens` lists the caller's tokens without secrets. Session only.
- `DELETE /api/v1/tokens/{token_id}` returns `204`. A session, or the token named (so a CLI can revoke itself, whatever its scope).
- `DELETE /api/v1/session` with a bearer: `403`.
- Creating and revoking insert `audit_events` rows in the same transaction; check the CHECK constraints in migrations 0003 to 0005 for allowed values.

- [ ] Write failing tests in `backend/tests/tasks_api.rs` for every Review Focus line, plus: forged bearer is `401` on every route; a read token reads and a write token creates, cancels and approves; a viewer with a write token gets `403`; expired and revoked tokens get `401`; `expires_in_days` 0 and 91 are `400`.
- [ ] Run them and see them fail.
- [ ] Implement.
- [ ] `cargo test -- --include-ignored`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`: all clean.

### Task 2: Documents

**Files:** `docs/decisions/0016-accounts-sessions-and-roles.md` (dated amendment), `docs/API_CONTRACTS.md` § 2 and endpoints, `docs/DATABASE.md` § 3.9, `PLAN.md` Milestone 3, `README.md` status, `PROJECT_CONTEXT.md`, `docs/THREAT_MODEL.md` where it says tokens do not exist, `.agent-state/`.

- [ ] Update each; run `powershell -File tools/validate-docs.ps1`; expect `RESULT: PASS`.
