# Current state

**Checked on 2026-12-22** on `feature/31-git-inspect`, from `dev` at `2debc63`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of tasks, events, providers, projects, command rules and settings, key storage, log files, the provider interface, a fake provider the Anthropic provider and the OpenAI-compatible provider, provider presets, retries and prices, Git and the reading of a folder |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1, issue #17 and M2 tasks 2.1 to 2.5 merged into `dev`; M3 3.1 (issue #31) in review. Recordings for four servers are missing from 2.3 (issue #23). Full CI is checked once per milestone (`AGENTS.md`, GitHub workflow). The M2 check passed on `876c5a9` on Ubuntu, Windows and macOS (run 51054237838), which also covers the earlier macOS results noted as pending. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
