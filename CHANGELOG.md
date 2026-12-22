# Changelog

## Unreleased

- New direction: an open-source desktop app and CLI that work in the user's own repository with the user's own API key. All guiding documents were rewritten, milestones M0 to M7 added, and a SQLite schema written. No program uses it yet.
- Version 0.2.0 is frozen. Its server, web app and Python worker will be removed in M5.
- The license is now Apache-2.0. Versions up to 0.2.0 stay under MIT.

## 0.2.0 (2026-12-21)

- A task is verified only by a check you attach (`devflow submit --check`, or the field on the New task screen), run in the sandbox. The model no longer judges its own answer; a task without a check completes as "not checked".
- The API and worker connect as limited database roles; only an on-request `admin` service holds the owner's password; `migrate` does not log the two roles' passwords. **Upgrading:** add `DEVFLOW_API_DB_PASSWORD` and `DEVFLOW_WORKER_DB_PASSWORD` to `.env`, then run `docker compose build`, `docker compose run --rm admin devflow-api migrate` and `docker compose up -d`.

## 0.1.0 (2026-12-21)

First version. No published build or installer exists. A separate coding agent reviewed security and recovery; no person outside the project has.

- Rust API: sign-in, personal access tokens, workspace roles, task submission, listing, cancel and approval, a task event stream, rate limits, metrics, retention and erasure.
- `devflow` command-line client.
- Web app, served by the API, and an unsigned Windows desktop app.
- Python worker: LangGraph workflow with PostgreSQL checkpoints, a mock model by default and local Ollama as an option.
- Tools after approval: file and Python tools in a container sandbox, and MCP tools that the operator lists.
- Workspace file upload and text search from a task.
- Compose setup for local use, with encrypted backup and restore.
