# Least-privilege database roles (issue #7, SR-22)

**Status:** Proposed. The owner chose how passwords are set on 2026-12-21; the rest awaits approval.

## Why

The API and worker connect as the PostgreSQL superuser. Anyone who takes over either process can read and change every table, drop the schema and delete the audit trail.

**Goals:** each process has only the table rights it uses; neither can change the schema or update or delete audit records; existing data keeps working.

**Not goals:** row-level security between workspaces, a secret manager, or separating `prune` and `erase` from the owner account.

## Approaches

1. **`devflow-api migrate` enables the logins (chosen).** A migration creates the roles without login; `migrate` gives them passwords from the environment. One command, on any PostgreSQL where the owner may create roles.
2. **The operator runs `ALTER ROLE` by hand.** Least code, but easy to skip, which leaves the superuser in use.
3. **A Compose init script.** Runs only on a new, empty volume.

## Design

| Role | Used by | May | May not |
|---|---|---|---|
| Owner (`POSTGRES_USER`) | `migrate`, `create-user`, `prune`, `erase`, backups | Everything | |
| `devflow_api` | `serve` | Read and write the tables its requests use; insert audit rows | Change the schema; update, delete or truncate `audit_events`; touch checkpoints |
| `devflow_worker` | the worker | Read and write tasks, outbox, approvals and checkpoints; read files; insert audit rows | Change the schema; update, delete or truncate `audit_events`; read users, sessions or tokens |

- **Migration `0017`** creates both roles if absent (`NOLOGIN`) and grants them their rights table by table. Roles belong to the whole PostgreSQL server, so creation tolerates a role that already exists or is created at the same moment.
- **Passwords:** when `DEVFLOW_API_DB_PASSWORD` and `DEVFLOW_WORKER_DB_PASSWORD` are set, `migrate` enables each login with its password. The passwords are never logged.
- **Compose:** `backend` connects as `devflow_api` and `worker` as `devflow_worker`. A new `admin` service, started only on request, holds the owner's password: `docker compose run --rm admin devflow-api migrate`. The API container never holds the owner's password.
- **Restore:** a dump holds the grants but not the roles, so `tools/backup.sh --restore` and the documented commands create the two roles first, and `migrate` afterwards sets their passwords.
- **Existing setups:** add the two passwords to `.env`, then run `migrate` through `admin` before starting the new API and worker.
- **A later table** must be granted in its own migration; a test fails if a role lacks a right that the API or worker needs.

## How it is checked

- As each role: the refused operations fail (schema change, audit update and delete, the worker reading `users`).
- The existing API and worker tests run again with the application connected as its limited role, so a missing grant fails a test.
- The Compose stack runs one task to completion, and the restore drill passes.

## Left to the builder

The exact grant list, found from those tests, and the wording of the documents that change (`.env.example`, `README.md`, `docs/DEPLOYMENT.md`, `docs/DATABASE.md`, the threat model and traceability rows).
