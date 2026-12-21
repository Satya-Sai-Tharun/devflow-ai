# Retrying a failed task

**Status:** approach chosen by the owner, 2026-12-19. The details marked **Proposed** are not yet
owner-approved.

## Why

`failed` is terminal and there was no way to run the work again except to type the prompt a second
time, with nothing linking the two tasks.

## Approaches

| | A: a new linked task | B: a new attempt on the same task |
|---|---|---|
| Lifecycle | Unchanged; `failed` stays terminal | Needs a `failed → queued` transition |
| Approvals, checkpoints | Fresh: keyed by the new task | Old decisions and checkpoint state must be fenced off |
| History | Two records, linked by `retry_of` | One record with numbered attempts |

The owner chose **A**. It changes no lifecycle rule and cannot replay an earlier approval.

## Contract

`POST /api/v1/tasks/{task_id}/retry`, body `{}`, `Idempotency-Key` required.

- Only a `failed` task can be retried; any other state is `409 conflict_invalid_transition` with
  `meta.current_state`.
- The new task copies the prompt, starts `queued` in the source task's workspace and gets its own
  dispatch intent. The source task does not change.
- The caller needs write access in that workspace. A viewer or a read token gets `403`; another
  workspace gets `404`.
- The same key for the same source replays. The same key for another source, or one already used
  to submit, is `409 conflict_idempotency_key_reuse`.
- The response and the task snapshot carry `retry_of`: the source task ID, or `null`.
- **Proposed:** the retrying user owns the new task; a failed task may be retried more than once.

## Data

`tasks.retry_of` references `tasks(id)` with `ON DELETE SET NULL`, so `prune` can delete an old
source task while its retry lives on.

## Not included

No automatic retry, no retry limit and no copying of steps or results.
