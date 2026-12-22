# M0. Alignment

**Goal:** decisions are made, old branches are sorted, and CI is ready, so that building can start.

## 0.1 The owner accepts or changes the four decisions

Done on 2026-12-22. The owner accepted ADRs [0017](../decisions/0017-open-source-local-first-desktop.md), [0020](../decisions/0020-sqlite-storage.md), [0021](../decisions/0021-worktrees-and-command-permission.md) and [0022](../decisions/0022-local-data-and-retention.md).

- [x] Set their status, and that of the records they supersede, and update the [index](../decisions/README.md).
- [x] Amend ADR 0010 to add Decline.

## 0.2 Sort the unmerged branches

Done on 2026-12-22. Eleven branches held work on 0.2.0 that was not in `dev`. The owner chose this for each. The branches are not in this repository; the owner keeps a copy:

| Branch | Holds | Decision |
|---|---|---|
| `docs/27-issue-first-workflow` | A working rule: start from an issue | Merge |
| `chore/16-ci-security-scans` | Secret scan and dependency audit | Merge, then extend in 0.3 |
| `chore/24-audit-python` | Audit of the Python lockfile; contains 16 | Close: Python is leaving |
| `chore/22-windows-bundle` | Installer bundle and release workflow | Close. Task 6.2 uses it as a reference |
| `feature/20-approval-dedupe` | Do not ask twice for the same change | Close. Task 4.3 has the idea |
| `feature/21-mcp-schema-validation` | Check MCP arguments | Close. Reference for M7 |
| `feature/17-attempt-history`, `feature/23-attempt-history-clients`, `feature/19-decision-rate-limit` | Server features | Close |
| `test/18-dispatch-crash` | A test of the outbox | Close. Task 4.6 has the case |
| `docs/26-current-state-0.2.0` | Old state file | Close |

- [x] The owner confirms each row.
- [x] Merge what is chosen through pull requests, and close the other pull requests and issues with a link to this table. Do not delete the branches without the owner's word.

**Check:** `git branch -r --no-merged dev` lists only branches the owner decided to keep.

## 0.3 CI for the rebuild

**Files:** `.github/workflows/ci.yml`

- [x] Keep the existing jobs. Limit `backend`, `cli`, `agent` and `web` to changes in `backend/`, `cli/`, `agent/`, `frontend/`, `compose.yaml`, `docs/openapi.json` (the web type check reads it) or the workflow file. Do it with a first job that lists changed files, so that a skipped job still reports success to branch protection.
- [x] Add job `engine`. Until `engine/Cargo.toml` exists it only loads the schema: `sqlite3 -bail :memory: ".read engine/migrations/0001_initial.sql"`, on Ubuntu. Task 1.1 adds the Rust checks on Ubuntu, Windows and macOS.
- [x] Add the secret scan and `cargo audit` from branch 16, for every lockfile.
- [ ] The owner adds `engine (ubuntu-latest)`, `engine (windows-latest)` and `engine (macos-latest)` to the required checks.

**Check:** a pull request that changes only a Markdown file is green and does not start PostgreSQL. A deliberately broken schema turns `engine` red; undo it.

## Finished when

- [x] No decision that M1 needs is Proposed.
- [ ] `dev` is green on GitHub.
