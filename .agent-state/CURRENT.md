# Current state

**Checked on 2026-12-22** at commit `cb6abcb` (`dev`), plus `feature/7-workspace-lifecycle` (pull request #8).

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules and error type, and the schema |
| Schema | Loaded in SQLite 3.53.1 in memory; 34 statements that must succeed or be refused behaved so. No Rust test yet |
| Milestone | M1, task 1.1 done. CI passed on Ubuntu and Windows; **macOS CI still has to pass once**. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
