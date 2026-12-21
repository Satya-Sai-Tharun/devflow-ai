# Security and recovery review

**Date:** 2026-12-21 · **Milestone:** 9 · **Status:** review by the author of the code, not independent

It covers the tool gateway, sandbox runner, MCP calls, uploaded files and search, erasure and
retention, and worker recovery. It read the code and ran the existing cases against real
PostgreSQL and Docker. No penetration testing and no dependency audit was done.

## Found and fixed

| Finding | Fix | Check |
|---|---|---|
| A file upload locked the workspace row against new tasks of that workspace | `FOR NO KEY UPDATE` | `tasks_api.rs`, failed before the fix |
| A runner that died left an MCP container with nothing to end it | the runner removes labelled MCP containers at start | `test_mcp.py` with Docker |
| A file name could hold line or paragraph separators | refused | `tasks_api.rs` |

## Checked

- **Tenant isolation:** task reads join membership; files are listed, deleted and searched only in the
  caller's or the task row's workspace; cases with a second user cover each.
- **Tools:** unlisted names are denied; writes, runs and MCP calls wait for a person; search only
  reads. A file or tool result cannot change what is allowed.
- **Sandbox:** no network, read-only root, no capabilities, memory, process, time and output limits,
  no host mount (`test_runner.py`).
- **Retention and erasure:** `retention.rs` and `erasure.rs`.
- **Recovery:** a killed worker's jobs finished after the lease (`PERFORMANCE.md`).

## Open

- Container isolation is not a boundary for hostile third-party code (ADR 0009).
- Two runners on one Docker host would remove each other's MCP containers at start.
- Text of a deleted file can stay in a finished task and in database backups.
- A task of a member removed from a workspace would still search it; no way to remove a member
  exists yet.
- Uploads have no rate limit beyond the workspace's size limits.
- Backup and restore had not been exercised. A later drill on the same day passed (`tools/restore-drill.sh`, `docs/DEPLOYMENT.md`); off-host and encrypted backups remain open.
