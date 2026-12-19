# Desktop App Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (native, one agent).

**Goal:** A Windows Tauri app that signs in through the browser and works with tasks.

**Architecture:** Two new API endpoints issue a token for a one-time code; the Rust side of the app
holds the token and makes every request; the web export is reused with one transport switch.

**Spec:** `docs/superpowers/specs/2026-12-20-desktop-app-design.md`

## Global Constraints

- Code: 32 random bytes, hashed, 60 s, single use. Token: scope `write`, 30 days, name `Desktop app`.
- Callback only `http://127.0.0.1:<1024-65535>/callback`; server `https`, or `http` to loopback.
- The web view never receives the token. No shell, fs or http plugin. No redirects followed.

## Review Focus

- A second local request hits the callback first with a wrong `state`: ignore it, keep waiting.
- A path such as `/api/v1/../x` or `//host` reaches the `api` command: refused.
- The token expired: the app returns to sign-in, not an error loop.
- The connect page opened without a session: sign in, then come back with the same parameters.
- A code used twice or after 60 s: the same refusal as a wrong one.

### Task 1: API (`backend/migrations/0013_native_codes.sql`, `backend/src/native.rs`, tests)

**Produces:** `POST /api/v1/native/codes {code_challenge} -> {code}` (session only);
`POST /api/v1/native/token {code, code_verifier} -> {token, expires_at}` (no credential).
- [ ] Failing tests (issue, exchange, reuse, expiry, wrong verifier, token and bearer refused on
  codes, cross-origin refused, audit rows); implement; pass; OpenAPI and types; commit.

### Task 2: Connect page (`frontend/app/connect/page.tsx`, `frontend/lib/connect.ts`)

**Produces:** `callbackUrl(params, code) -> string | null` (null for a bad port, challenge or state).
- [ ] Failing unit tests; page with "Allow" and "Cancel"; sign-in returns to it; commit.

### Task 3: Shell (`frontend/src-tauri/`)

**Produces:** commands `server() -> Option<String>`, `sign_in(server)`, `sign_out()`,
`api(method, path, body) -> {status, body}`, `follow(path, channel)`, `unfollow(id)`.
- [ ] Failing Rust tests for the address rule, path rule, PKCE, callback parsing, redirect
  refusal; implement; `cargo test`, clippy, fmt; commit.

### Task 4: Transport (`frontend/lib/transport.ts`, `api.ts`, sign-in and settings screens)

- [ ] Failing tests for the Tauri and web transports; in the app sign-in shows the server field,
  no password, and settings shows no token list; web tests and build unchanged; commit.

### Task 5: Run, review, merge

- [ ] Build the app; drive sign-in, list, new, live, approval and sign-out on Windows.
- [ ] Security review; ADR 0012, `ARCHITECTURE.md`, `README.md`, `.agent-state/`; all checks;
  delete `NEXT_SESSION_PROMPT.md` (the work is done); merge into `dev`. No push.
