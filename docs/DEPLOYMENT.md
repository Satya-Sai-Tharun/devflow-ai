# Deployment Readiness Notes

**Status:** Planning guidance only. The repository does not include a production deployment configuration, reverse proxy, secret manager integration, or production security review. The current Compose setup is intended for local development.

The accepted deployment topology decision is recorded in [`decisions/0004-deployment-topology.md`](decisions/0004-deployment-topology.md); this guide covers operational requirements and does not select or configure a production target.

## Build and run

The backend image is built from the repository root with `backend/Dockerfile`, and the worker image from `agent/` with `agent/Dockerfile` (non-root, locked dependencies, no published port); local Compose configuration is in the root `compose.yaml`. A future server deployment can build and run the same backend image, but must provide separate production configuration and reviewed infrastructure. Do not publish the local development Compose settings as a production deployment.

The API image also builds the web app and serves it from the same origin (`DEVFLOW_WEB_DIR`, set in the image; unset serves the API only). The session cookie is `Secure`, so anything other than `localhost` needs TLS in front.

## Production configuration and exposure

- Supply production database credentials and application secrets from a secret manager or deployment platform. Do not use `.env.example` or the development-only values copied by `start-dev.bat`.
- Require HTTPS at a maintained reverse proxy or managed ingress, and configure trusted proxy headers deliberately.
- Keep PostgreSQL and the backend on a private container network. Expose only the reverse proxy's required public ports; do not publish the database port publicly.
- Select production hostnames and CORS policy, and plan secret rotation, before exposing the API. Sign-in, access tokens and workspace roles are built (ADR 0016); they have had no independent security review.

## Database and operations

- Persist PostgreSQL data on durable storage. Before production use, schedule [encrypted backups](#backup-and-restore) and keep a copy off the host.
- Give the API and the worker their limited roles, `devflow_api` and `devflow_worker` (migration `0017`), and keep the owner's password for `migrate`, `create-user`, `prune`, `erase` and backups.
- Apply migrations (`devflow-api migrate`) as a controlled one-shot release step, not from each backend replica's startup. Confirm the target environment and backup/rollback plan before migration.
- Use `/healthz` for process liveness and `/readyz` for database and migration readiness. Restrict operational access as appropriate for the chosen ingress.
- Collect container logs centrally, redact credentials and sensitive payloads, and define retention and alerting.
- Set restart policies and resource bounds to match the server platform; do not treat container restart as database backup or recovery.

## Backup and restore

### Encrypted backups

`tools/backup.sh` dumps the running database and encrypts it with `gpg` (AES-256) as it leaves the container. Run it from the repository root in Git Bash or another POSIX shell that has `gpg` and Docker:

```sh
bash tools/backup.sh /d/devflow-backups                                  # make a backup
bash tools/backup.sh --restore /d/devflow-backups/devflow-<time>.dump.gpg  # into an empty database
```

- Give a folder that is off this machine or copied off it, such as an external disk or a synced drive.
- `gpg` asks for the passphrase. A backup cannot be read without it, so keep it somewhere other than the backup folder. For a scheduled run, put it in a file only you can read and name that file in `DEVFLOW_BACKUP_PASSPHRASE_FILE`.
- Nothing schedules the script or removes old backups.

### By hand, without encryption

PostgreSQL holds all durable state, including uploaded files. Sandbox workspaces live in memory and are not backed up. These commands work with the Compose setup, in PowerShell and in a POSIX shell.

Back up, with the API and worker stopped so no task changes during the dump:

```sh
docker compose stop backend worker
docker compose exec -T postgres sh -c 'pg_dump -U $POSTGRES_USER -d $POSTGRES_DB -Fc -f /tmp/devflow.dump'
docker compose cp postgres:/tmp/devflow.dump devflow.dump
docker compose start backend worker
```

Copy the file with `docker compose cp`; redirecting `pg_dump` output in Windows PowerShell 5.1 corrupts it.

Restore into an empty database. `down -v` permanently deletes the current database, so first check that the dump file is present and is the one you want:

```sh
docker compose down -v
docker compose up -d --wait postgres
docker compose exec -T postgres sh -c 'createuser -U $POSTGRES_USER --no-login devflow_api'
docker compose exec -T postgres sh -c 'createuser -U $POSTGRES_USER --no-login devflow_worker'
docker compose cp devflow.dump postgres:/tmp/devflow.dump
docker compose exec -T postgres sh -c 'pg_restore -U $POSTGRES_USER -d $POSTGRES_DB --exit-on-error /tmp/devflow.dump'
docker compose run --rm admin devflow-api migrate
docker compose up -d
```

The dump holds what each role may do but not the roles, so they are created first; `migrate` then sets their passwords. Then check `/readyz`.

- A dump holds prompts, results, file contents and credential hashes. Protect it like the database.
- A restore brings back data erased after the dump was taken, and sessions or tokens revoked after it. Keep a record of erasures and revocations; run `devflow-api erase` again and revoke again.
- Run `bash tools/restore-drill.sh` to try the procedure on a throwaway stack. It backs up and restores with `tools/backup.sh`, and passed on 2026-12-21 on one Windows machine with a few rows. Typing the passphrase at the prompt, off-host storage, point-in-time recovery and the time a large database takes were not covered.

## Native application releases

- Sign Windows installers; sign and notarize macOS builds; release Android and iOS through their stores.
- iOS and macOS builds need a macOS build machine and an Apple developer account.
- Sign desktop updates and keep the signing key outside the repository.
- Keep the API compatible with older installed clients and define a minimum supported version.

## Current limits

Sign-in, access tokens, workspace roles, approvals and erasure are built. Not provided here: production secret handling, a reverse proxy or TLS, scheduled backups, log collection, alerting, or a verified deployment (the API exposes metrics when `DEVFLOW_METRICS_TOKEN` is set). No independent security or operations review has been done, and one is required before any public deployment. This repository configures no cloud resources or production credentials.
