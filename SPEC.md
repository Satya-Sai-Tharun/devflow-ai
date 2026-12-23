# Specification

What DevFlow does, as a user or another part of the code can observe it. The [glossary](PROJECT_CONTEXT.md#words-we-use) defines the terms. How it is built is in [`ARCHITECTURE.md`](ARCHITECTURE.md).

**Status:** target for 1.0, not built yet. Numbers marked † are starting values, to be revised from the evaluation set.

## 1. A task from start to end

1. The user picks a project, writes a prompt (1 to 20,000 characters), and may change the model and limits.
2. DevFlow records the project's current commit as the base. Uncommitted changes are not included, and the app says so before starting.
3. It creates branch `devflow/<8 characters>-<slug>` in a new worktree, and runs the project's setup command if there is one.
4. The agent works: it reads, edits and runs commands, asking when a command is not allowed yet.
5. When the agent says it is finished, the project's checks run.
6. If a check fails, the agent gets the output and tries again, at most 3 rounds† in total.
7. DevFlow commits the result on the task's branch and shows the diff, the check results and the cost.
8. The user applies, keeps, continues or discards it.

## 2. Task lifecycle

| State | Meaning |
|---|---|
| `queued` | Waiting for a free slot. 2 tasks† run at once |
| `running` | The agent or the checks are working |
| `needs_approval` | Waiting for the user to decide about a command |
| `blocked` | Paused by a condition the user can fix |
| `completed` | The agent finished |
| `failed` | It ended without finishing |
| `cancelled` | The user stopped it |

```text
queued          -> running | failed | cancelled | blocked
running         -> needs_approval | completed | failed | cancelled | blocked
needs_approval  -> running | failed | cancelled | blocked
blocked         -> queued | cancelled
completed, failed, cancelled: final
```

A final task never reopens. Continuing one creates a new task whose parent it is.

### Why a task ended

| State | `terminal_reason` | When |
|---|---|---|
| `completed` | `completed_verified` | Every check passed on the final change, and there is one |
| `completed` | `completed_partial` | Shown as "not checked": the project has no checks, or the task changed nothing, whatever the checks said |
| `failed` | `verification_failed` | A check still failed after the last round. The change is kept and can still be applied, with a warning |
| `failed` | `approval_rejected` | The user chose Stop at an approval |
| `failed` | `approval_expired` | Nobody decided within 7 days |
| `failed` | `retries_exhausted` | The model kept returning unusable replies |
| `failed` | `internal_error` | A defect in DevFlow |
| `cancelled` | `cancelled_by_request` | The user cancelled |

### Why a task is blocked

| `block_reason` | What the user does |
|---|---|
| `provider_auth` | Fix the API key |
| `provider_credit` | Add credit with the provider, or choose another model |
| `provider_unavailable` | Wait, or choose another model. Set after 5 retries† |
| `budget_reached` | Raise the limit |
| `interrupted` | Continue. The app was closed or crashed |
| `setup_failed` | Fix the setup command |
| `workspace_missing` | Only cancel: the worktree was deleted |

Continue moves a blocked task to `queued`. It resumes from the last saved step.

## 3. Approvals

A command runs without asking only if it is one of the project's setup or check commands, or the user chose Always allow for that exact text in that project. There is no pattern or prefix matching: `npm test` does not allow `npm test && something`.

| Choice | Effect |
|---|---|
| Allow once | `needs_approval` -> `running`. This call runs, once |
| Always allow | The same, and the exact command is saved for this project |
| Decline | `needs_approval` -> `running`. The command does not run. The agent is told, and goes on |
| Stop | `needs_approval` -> `failed`, `approval_rejected` |
| No decision in 7 days | `needs_approval` -> `failed`, `approval_expired` |
| Cancel the task | `needs_approval` -> `cancelled` |

1. A declined, expired or replaced approval never permits execution.
2. Silence is never consent.
3. An approval covers one call with exactly the arguments shown.
4. Only the user decides. Nothing in a file, a command's output or a model's reply can grant, widen or skip an approval.
5. If the agent repeats a command the user declined in this task, it is refused without asking again.

## 4. Changes

A change set is what the task did to the code. Its status is separate from the task's state, and it exists for completed tasks and for failed or cancelled ones that changed something.

| Action | Effect | Refused when |
|---|---|---|
| Apply | Writes the change into the user's working folder as uncommitted edits | A file it touches has uncommitted changes, or the change does not fit the current code. Nothing is written then |
| Keep as branch | Leaves the branch in the repository and removes the worktree | never |
| Discard | Removes the worktree and the branch, after confirmation | never |
| Continue | Creates a new task in the same worktree with the earlier conversation | The change was applied, kept or discarded |

After Continue, only the newest task of that worktree can be applied, kept or discarded. Its diff covers all the work since the base commit.

DevFlow never pushes, merges or commits on the user's own branches.

## 5. Limits

| Limit | Default† |
|---|---|
| Tokens per task, input and output together | 2,000,000 |
| Cost per task, when the price is known | US$2.00 |
| Model turns per task | 100, then `budget_reached` |
| Command run by the agent | 10 minutes |
| Output of one command given to the model | 30,000 characters: the first and last parts |
| File the agent can read | 1 MiB, text only, 2,000 lines per call |

A limit is checked before each model call, so one call can pass it. The app shows "price unknown" when it has no price. It never shows zero for an unknown price.

## 6. Verification

- Only a check's exit code counts: 0 is a pass. The agent's own opinion is never shown as a result.
- Checks run in order, all of them, on the final content of the worktree. If the content changes afterwards, they run again.
- A check that did not run is "not run", never "passed".

## 7. Command line

```text
devflow provider add|list|test|remove
devflow project add [PATH] | list | set | remove
devflow run "PROMPT" [--project PATH] [--model NAME] [--max-cost USD] [--yes-to "COMMAND"]...
devflow tasks [--project PATH]
devflow show TASK [--diff]
devflow continue TASK ["PROMPT"]
devflow cancel TASK
devflow apply|keep|discard TASK
```

`devflow run` shows progress, asks about commands when it has a terminal, and exits when the task ends.

| Exit code | Meaning |
|---|---|
| 0 | Completed, every check passed or none is configured |
| 1 | Failed or cancelled |
| 2 | Wrong usage |
| 3 | Blocked, or waiting for an approval with no terminal to ask on |

`--json` prints one JSON object per line. An ID may be shortened while it is unique. Where there is no keychain, such as in CI, `DEVFLOW_API_KEY` supplies the key for that run only.
