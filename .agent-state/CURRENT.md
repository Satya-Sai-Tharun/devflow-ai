# Current state

**Checked on 2026-12-22** on `feature/23-openai-compatible`, from `dev` at `e80655c`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. New code: `engine/` with the lifecycle rules, error type, data folder, database opening, storage of tasks, events, providers, projects, command rules and settings, key storage, log files, the provider interface, a fake provider the Anthropic provider and the OpenAI-compatible provider |
| Schema | Created and migrated by the engine; constraints covered by Rust tests |
| Milestone | M1, issue #17 and M2 tasks 2.1 and 2.2 merged into `dev`; macOS CI was pending at the merges of the 1.5 fixes, #17, 2.1 and 2.2. M2 task 2.3 (issue #23) in review: only Ollama is recorded and tried by hand. Since 2026-12-22 full CI is checked once per milestone (`AGENTS.md`, GitHub workflow); next at the end of M2. From M0 the owner still has to require the `engine` checks once they reach `main` |
| Unmerged branches | None here. The owner keeps the nine closed ones from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
