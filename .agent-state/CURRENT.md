# Current state

**Checked on 2026-12-22** at commit `51c9803` (`feature/15-keys-logs`), with `dev` merged in.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of tasks, events, providers, projects, command rules and settings, key storage and log files |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1, tasks 1.1 to 1.4 done; 1.5 in review (issue #15). The `engine` checks passed on Ubuntu, Windows and macOS for task 1.3. For 1.5 they passed on Ubuntu and Windows; macOS passed before the review fixes and is pending for them. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
