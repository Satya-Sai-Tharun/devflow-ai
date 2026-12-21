# Changelog

## 0.1.0 (2026-12-21)

First version. No published build or installer exists. A separate coding agent reviewed security and recovery; no person outside the project has.

- Rust API: sign-in, personal access tokens, workspace roles, task submission, listing, cancel and approval, a task event stream, rate limits, metrics, retention and erasure.
- `devflow` command-line client.
- Web app, served by the API, and an unsigned Windows desktop app.
- Python worker: LangGraph workflow with PostgreSQL checkpoints, a mock model by default and local Ollama as an option.
- Tools after approval: file and Python tools in a container sandbox, and MCP tools that the operator lists.
- Workspace file upload and text search from a task.
- Compose setup for local use, with encrypted backup and restore.
