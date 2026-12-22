# Current state

**Checked on 2026-12-22** at commit `764f434` (`feature/11-tasks-events`), with `dev` merged in.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, and storage of tasks, events, providers, projects, command rules and settings |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1, tasks 1.1 to 1.4 done. The `engine` checks passed on Ubuntu, Windows and macOS for task 1.3 (PR #14). From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
