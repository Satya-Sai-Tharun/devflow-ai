# Current state

**Checked on 2026-12-22** on `feature/19-neutral-types`, from `dev` at `36eff79`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of tasks, events, providers, projects, command rules and settings, key storage, log files, the provider interface and a fake provider |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1 tasks 1.1 to 1.5 and issue #17 merged into `dev`; macOS CI is pending for the 1.5 review fixes and for #17. M2 task 2.1 (issue #19) in review. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
