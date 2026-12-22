# 0016. Accounts, credential lifetimes and role permissions

- **Status:** **Superseded** by [0017](0017-open-source-local-first-desktop.md), 2026-12-22
- **Date:** 2026-12-18
- **Deciders:** project owner
- **Supersedes / Superseded by:** resolves items ADR 0003 left open
- **Related requirements:** PR-001, PR-004
- **Related documents:** `docs/API_CONTRACTS.md`, `docs/DATABASE.md`, `docs/SECURITY.md`, ADRs 0003, 0006, 0015

> **Owner decision (2026-12-18):** Accounts are created by an operator command; the "balanced" lifetimes; viewers only read.
>
> **Amendment (2026-12-19, owner decision):** Token scopes are `read` and `write`; `write` includes `read`.

## Context

Sign-in could not be built until account creation, lifetimes, lockout and role permissions were decided.

## Decision

- **Accounts:** `devflow-api create-user NAME` creates a user and a workspace they own. There is no public sign-up.
- **Passwords:** 12 to 256 characters, hashed with Argon2id (19 MiB, 2 passes, 1 lane).
- **Sessions:** end after 8 hours idle or 7 days. **CLI tokens:** at most 90 days.
- **Lockout:** 5 failed sign-ins lock the account for 15 minutes.
- **Roles:** `owner` and `member` create, cancel and approve any task in the workspace; `viewer` only reads.
- **Amendment, 2026-12-19 (owner decision):** a `viewer` reads a task's status and result but not the prompt of a task someone else submitted. The result summary and an approval's summary are agent text and may restate it.
- **Token scopes (2026-12-19):** `read` and `write`; `write` includes `read`. A token never exceeds its user's role.

## Implementation notes

- The text of a submitted task is stored, because the agent needs it to do the work. ADR 0006's "no raw prompts" concerns model prompts and replies kept for evaluation.
- A user's first workspace receives their tasks. Choosing among several workspaces is not designed.
- **Proposed** (2026-12-19 plan, not an owner decision): a `read` token may only `GET` and `HEAD`. A token cannot create or list tokens, so it cannot renew itself past 90 days, and cannot end a session; it can revoke itself.

## Alternatives considered

- **Open sign-up.** Rejected by the owner.

## Consequences

- Anyone who knows a username can lock that account for 15 minutes. There is no rate limit by network address yet.
- Still open: offline self-hosting, an administrator role, invitations, password change and native-client sign-in.

## Verification

`backend/tests/tasks_api.rs` covers sessions, lockout, roles, workspace isolation and token scopes, expiry and revocation against PostgreSQL.
