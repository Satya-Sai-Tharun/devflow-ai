# Current state

**Checked on 2026-12-22** at commit `6950187` (`dev`), plus task 0.3 on branch `chore/40-ci-for-rebuild`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. The only new code is `engine/migrations/0001_initial.sql` |
| Schema | Loaded in SQLite 3.53.1 in memory; 34 statements that must succeed or be refused behaved so. No Rust test yet |
| Milestone | M0. Tasks 0.1 to 0.3 done on 2026-12-22. Left: the owner adds `engine` to the required checks once it reaches `main` |
| Unmerged branches | Nine from 0.2.0, closed and kept, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
