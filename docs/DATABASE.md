# Database

**Status:** the engine creates, migrates and backs up the database, and its tests check the constraints. No program uses the engine yet. Decision: [ADR 0020](decisions/0020-sqlite-storage.md).

The one source for columns and constraints is [`engine/migrations/0001_initial.sql`](../engine/migrations/0001_initial.sql). This document explains them and does not repeat them.

## Where it is

`devflow.db` in the app's data folder, next to `worktrees/`, `logs/` and `backups/`:

| System | Folder |
|---|---|
| Windows | `%LOCALAPPDATA%\DevFlow` |
| macOS | `~/Library/Application Support/DevFlow` |
| Linux | `$XDG_DATA_HOME/devflow`, or `~/.local/share/devflow` |

`DEVFLOW_DATA_DIR` changes it, for tests and portable use. The folder is created readable by its owner only; an existing folder keeps its permissions. `devflow.lock` in it lets one process at a time open and migrate the database.

## Tables

```mermaid
erDiagram
    providers ||--o{ projects : "is default for"
    projects ||--o{ project_checks : "is proven by"
    projects ||--o{ command_rules : "always allows"
    projects ||--o{ tasks : "has"
    tasks ||--o{ tasks : "is continued by"
    tasks ||--o{ task_events : "records"
    tasks ||--o{ messages : "holds"
    messages ||--o{ tool_calls : "asks for"
    tool_calls ||--o| approvals : "may need"
    tasks ||--o{ model_calls : "spends"
    tasks ||--o{ check_runs : "is checked by"
    tasks ||--o| change_sets : "produces"
```

| Table | Holds | Note |
|---|---|---|
| `settings` | App preferences as JSON values | Unknown keys are ignored |
| `providers` | Name, protocol, address, default model | **No key.** The keychain entry is named by the provider's `id` and holds the address it was saved for with the key |
| `projects` | Folder, default provider and model, setup command, container image | `path` is canonical, so one folder is one project |
| `project_checks` | Check commands in order | |
| `command_rules` | Commands the user always allows | Exact text |
| `tasks` | State, prompt, worktree, limits, claim, what the copy held when the agent began | |
| `task_events` | The timeline | Append-only; also the audit record |
| `messages` | The conversation, provider-neutral | `compacted` rows are shown but not sent; `sent_as` holds what is sent in place of a row's content |
| `tool_calls` | Each call, its arguments, status and output | `unknown` means the app stopped while it ran |
| `approvals` | Each question and its answer | One open per task, decided once |
| `model_calls` | Tokens, cost, duration | `cost_microusd` is `NULL` when unknown |
| `check_runs` | Each check in each round | `passed` requires exit code 0 |
| `change_sets` | Size of the change, and what the user did with it | |

There is no table for branches or diffs. Git has them.

## Rules

1. **Connections** set `foreign_keys = ON`, `journal_mode = WAL`, `synchronous = NORMAL` and `busy_timeout = 5000`.
2. **State changes** go through one function that checks the transition, updates `tasks` and adds the event, in one transaction started with `BEGIN IMMEDIATE`.
3. **A runner's writes** contain `WHERE runner_id = ?`. No row changed means the claim is lost, and the runner stops.
4. **Order of saving:** the assistant's message and its tool calls together, then each call as `running`, then its result. The next model call happens after all results are saved.
5. **Outputs** are limited before they are stored: 256 KiB for each tool call and check.
6. **Parameters are bound.** SQL is never built from text.
7. **A new query** over a growing table comes with `EXPLAIN QUERY PLAN` in the pull request.

## Migrations

- A file named `NNNN_description.sql`. A released migration never changes.
- They run when the database opens. If any is pending, the database is first copied to `backups/devflow-<version>.db`, where `<version>` is the last migration it had; the newest 3 copies are kept.
- A database newer than the app is refused with a clear message and is not touched.
- Each migration has a test that starts from the previous version with data in it.

## Deleting

Deleting a task removes its rows by cascade, then its worktree, then its branch unless it was kept. If a file cannot be removed, the row is already gone and the leftover folder is removed at the next start, which deletes any folder in `worktrees/` that no task names. Deleting a project does this for its tasks and never touches the project's own folder.
