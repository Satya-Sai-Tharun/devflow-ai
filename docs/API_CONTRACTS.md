# App commands and events

**Status:** target. How the desktop window talks to the engine. There is no network API.

The window calls a Tauri command by name with one JSON object, sent as `input`, and gets one back. Types are Rust structs in `engine/src/wire.rs`, exported to `frontend/lib/engine-types.ts` with `ts-rs`. **Those structs are the source for field names;** this document is the source for behaviour. The CLI calls the same `Engine` methods.

## Commands

| Command | Input | Returns |
|---|---|---|
| `app_status` | | version, data folder, size, Git version or `null`, whether setup is finished |
| `list_providers` | | providers, each with `has_key` |
| `save_provider` | provider, optional `key` | provider |
| `test_provider` | `provider_id` | models, or an error |
| `delete_provider` | `provider_id` | |
| `open_key_page` | `preset` | Opens the provider's key page in the browser. Takes no address |
| `inspect_folder` | `path` | whether it is a repository, its branch, uncommitted file count, suggested setup and checks |
| `add_project`, `update_project` | project with checks | project |
| `list_projects` | | projects with counts of tasks waiting for the user |
| `remove_project` | `project_id` | |
| `list_rules`, `delete_rule` | `project_id`, or `rule_id` | rules |
| `create_task` | `project_id`, `prompt`, optional model and limits | task |
| `list_tasks` | optional `project_id`, `before`, `limit` up to 100 | tasks, newest first, each with its change set or `null` |
| `get_task` | `task_id` | task, open approval, latest checks, change set, usage |
| `get_diff` | `task_id`, optional `path` | list of files, or one file's hunks |
| `cancel_task` | `task_id` | task |
| `continue_task` | `task_id`, optional new limits, provider or model | the same task, `queued`. Only from `blocked` |
| `follow_up` | `task_id`, `prompt` | a new task in the same worktree. Only from a final state |
| `decide_approval` | `approval_id`, `decision` | task |
| `apply_changes`, `keep_branch`, `discard_changes` | `task_id` | change set |
| `delete_task` | `task_id` | nothing. Refused while the task is running, and for the newest task of shared work while older ones exist |
| `follow_task` | `task_id`, `after_seq`, a channel | events, until `unfollow_task` |
| `get_settings`, `save_settings` | settings | settings |
| `preview_diagnostics`, `save_diagnostics` | path for saving | text. Saving writes what the last preview showed |
| `delete_all_data` | | nothing. Refused while a task is running |

`decision` is `allow_once`, `allow_always`, `decline` or `stop`.

A key travels from the window to the engine once, in `save_provider`. No command returns one.

## Errors

```json
{ "code": "conflict", "message": "This request was already decided.", "detail": null }
```

`message` can be shown to a person. The window chooses what to do by `code`:

| Code | Meaning |
|---|---|
| `invalid_input` | A field is wrong. `detail` names it |
| `not_found` | No such object |
| `conflict` | The object changed. Reload and show it |
| `git_missing`, `not_a_repository`, `no_commits` | The folder cannot be used |
| `provider_auth`, `provider_credit`, `provider_unavailable`, `provider_rejected` | From the model provider |
| `keychain_unavailable` | The key cannot be stored or read |
| `apply_dirty` | Files the change touches have uncommitted edits. `detail` lists them |
| `apply_conflict` | The change does not fit. `detail` lists the files |
| `database_newer` | This app is older than its data |
| `internal` | A defect. `detail` holds a log reference and nothing else |

## Events

`follow_task` first sends every stored event after `after_seq`, then new ones as they happen. Stored events have a `seq` that rises by 1. The window keeps the last one and passes it when it follows again. If a number is missing, it calls `get_task` and follows from the start.

| Kind | Data |
|---|---|
| `status_changed` | `from`, `to`, `reason`. `from` is `null` in a task's first event. States are `queued`, `running`, `needs_approval`, `blocked`, `completed`, `failed`, `cancelled` |
| `stage_changed` | `preparing`, `working` or `checking` |
| `agent_text` | The finished text of one turn |
| `plan_updated` | The agent's list of steps with their status |
| `tool_started`, `tool_finished` | Tool, short description, status, duration |
| `approval_requested`, `approval_decided` | Approval id, action, decision |
| `check_finished` | Round, name, status, duration |
| `usage` | Total tokens and cost so far |
| `changes_updated` | Files changed, lines added and removed |
| `conversation_compacted` | Number of messages replaced |

**Not stored,** without a `seq`, sent only while they happen: `text_delta` (a piece of the reply being written), `text_restart` (the call is made again: drop those pieces) and `command_output` (a piece of a running command's output). Losing one does no harm: the stored event that follows holds the final text.

## Changing this contract

Change the Rust type, run `DEVFLOW_EXPORT_TYPES=1 cargo test -p devflow-engine types_are_up_to_date`, and commit the generated file with it. CI fails when they differ. The app and its engine ship together, so there are no versions to support.
