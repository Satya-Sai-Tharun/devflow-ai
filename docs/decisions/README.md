# Architecture decision records

Why the project is built the way it is. One record per decision.

## Rules

1. An accepted record is not rewritten. A new record supersedes it, and only the old record's status line changes.
2. **Proposed** is not binding. No code that depends on a proposed record is written until the owner accepts it.
3. A record is needed for product scope, core architecture, security boundaries, data retention, deployment and major dependencies. Naming, file layout and test helpers need none.
4. Each record has a status, date and deciders, then Context, Decision, Alternatives considered, Consequences and Verification.
5. The documents a decision affects change in the same pull request.

Statuses: Proposed, Accepted, Rejected, Superseded, Deprecated.

## Waiting for the owner

[0024](0024-commands-in-a-container.md), commands in a container. [M5B](../milestones/M5B-containers.md) does not start before it is accepted.

## Current direction

| ADR | Title | Status |
|---|---|---|
| [0010](0010-approval-outcome-transitions.md) | Approval outcomes | Accepted; amended 2026-12-22 to add Decline |
| [0017](0017-open-source-local-first-desktop.md) | Open-source, local-first desktop product | Accepted 2026-12-22; license changed by 0023 |
| [0018](0018-built-in-agent-own-keys.md) | Built-in coding agent with the user's own API key | Accepted 2026-12-22 |
| [0019](0019-rust-engine.md) | One Rust engine in place of the Python worker | Accepted 2026-12-22 |
| [0020](0020-sqlite-storage.md) | SQLite as the local database | Accepted 2026-12-22 |
| [0021](0021-worktrees-and-command-permission.md) | Git worktrees for isolation, permission for commands | Accepted 2026-12-22 |
| [0022](0022-local-data-and-retention.md) | Local data and retention | Accepted 2026-12-22 |
| [0023](0023-apache-license.md) | Apache License 2.0 | Accepted 2026-12-22 |
| [0024](0024-commands-in-a-container.md) | Commands in a container, as an option | **Proposed** |

## Records of version 0.2.0

They explain the code in `backend/`, `agent/` and the current `frontend/`.

| ADR | Title | Status |
|---|---|---|
| [0001](0001-mvp-stack-and-interface-boundaries.md) | MVP stack and interface boundaries | Accepted, in part superseded by 0017 |
| [0002](0002-durable-job-dispatch.md) | Durable job dispatch and recovery | Superseded by 0020 |
| [0003](0003-auth-and-tenancy.md) | Authentication and tenancy | Superseded by 0017 |
| [0004](0004-deployment-topology.md) | Deployment topology | Superseded by 0017 |
| [0005](0005-model-provider-strategy.md) | Model provider strategy | Superseded by 0018 |
| [0006](0006-data-retention-and-privacy.md) | Data retention and privacy | Superseded by 0022 |
| [0007](0007-runtime-and-package-managers.md) | Runtimes and package managers | Accepted; its Python part ends with 0019 |
| [0008](0008-database-identity-and-migrations.md) | Database identity and migrations | Superseded by 0020 |
| [0009](0009-tool-execution-sandbox.md) | Tool execution sandbox | Superseded by 0021 |
| [0011](0011-data-access-layer.md) | Data access layer | Superseded by 0020 |
| [0012](0012-rust-backend-and-tauri-clients.md) | Rust backend and Tauri clients | Accepted, in part superseded by 0017 |
| [0013](0013-python-langgraph-agent.md) | Python LangGraph agent | Superseded by 0019 |
| [0014](0014-agent-checkpoint-storage.md) | Agent checkpoint storage | Superseded by 0019 |
| [0015](0015-roles-cancellation-expiry-events.md) | Roles, cancellation, expiry and events | Superseded by 0020 |
| [0016](0016-accounts-sessions-and-roles.md) | Accounts, sessions and roles | Superseded by 0017 |
