# Current state

**Checked on 2026-12-22** on `dev`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Removed from `dev` on 2026-12-22 |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of tasks, events, providers, projects, command rules and settings, key storage, log files, the provider interface, a fake provider the Anthropic provider and the OpenAI-compatible provider, provider presets, retries and prices, Git, the reading of a folder, task worktrees, the path guard, file tools, search, commands, diff and apply, the task runner the agent loop, and the `devflow` command line in `cli/` |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M0 to M3 tasks merged into `dev`; the M3 CI run passed on Ubuntu, Windows and macOS on the pull request that fixed it (run 51082676346). M4 merged, with real tasks on a local model on Windows and Linux; no hosted provider tried. The M4 CI run passed on Ubuntu, Windows and macOS (run 51114057944). M5 in progress: 5.1 to 5.8; its "Finished when" is open. Recordings for four servers are missing from 2.3 (issue #23). Full CI is checked once per milestone (`AGENTS.md`, GitHub workflow). From M0 the owner still has to require the `engine` checks once they reach `main`, and to drop the `cli` check, which no longer exists |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
