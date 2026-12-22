# Current state

**Checked on 2026-12-22** at commit `ed01887` (`dev`), plus the redesign on branch `docs/product-redesign`.

| Subject | State |
|---|---|
| Released | 0.2.0, tag `v0.2.0`: server, web app, CLI, Python worker. Frozen |
| New product | Designed in the documents. The only new code is `engine/migrations/0001_initial.sql` |
| Schema | Loaded in SQLite 3.53.1 in memory; 34 statements that must succeed or be refused behaved so. No Rust test yet |
| Milestone | M0. Task 0.1 done: the owner accepted ADRs 0017, 0020, 0021 and 0022 on 2026-12-22 |
| Unmerged branches | Eleven from 0.2.0, listed in [M0](../docs/milestones/M0-alignment.md) task 0.2 |
| Signing, installers, updates | None |

Update this file when a task changes any row. Keep it to one screen: history belongs in Git.
