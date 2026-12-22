# Current state

**Checked on 2026-12-22** at commit `30014e0` (`dev`), plus `feature/9-open-database`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of providers, projects, command rules and settings, key storage and log files |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1, tasks 1.1, 1.2 and 1.4 done; 1.5 in review (issue #15); 1.3 in pull request #14. macOS CI is skipped for now, so macOS is pending. CI result for 1.2, including the first macOS run, is on its pull request. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
