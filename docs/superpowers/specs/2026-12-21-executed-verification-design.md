# Verification by executed checks (issue #6, SR-20)

**Status:** Proposed. The owner chose where checks come from and what happens without one on 2026-12-21; the rest awaits approval.

## Why

Verification is the model judging its own answer. It passed wrong answers and usually failed a correct "not in the files" ([measurements](../../PERFORMANCE.md)).

**Goals:** "passed" means a check ran and exited 0; a task with nothing to run says "not checked"; the check's output can be read.

**Not goals:** generating checks, running a repository's test suite, or checks in other languages.

## Approaches

1. **The submitter attaches a Python check (chosen).** Strong and honest; only tasks with a check can be verified.
2. **Automatic rules** (last script exited 0, the answer quotes a search result). No input, but proves little.
3. **Expected text in the answer.** Small, but cannot test code the task wrote.

## Design

**Submitting.** A task takes an optional `check`: Python source, at most 16 KiB, shown with the task to those who may read its prompt. The CLI takes `devflow submit "…" --check check.py`; the web New task screen has an optional field. A retry keeps the check, and it counts toward the idempotency digest.

**What the check sees.** The variable `answer` holds the task's final answer, and the working folder is the task's sandbox, so it can open the files the task wrote. It runs with `python -I`, so a file the task planted cannot shadow a standard module; to import the task's own code the check adds the folder to `sys.path`.

```python
assert "300" in answer
```

**Running it.** After the answer, the worker sends the check to the runner, which runs it in the task's sandbox (creating one if the task used no tools) under the existing time, memory, output and network limits. It needs no approval: the person who submitted the task wrote it.

| Situation | Task ends | Verification |
|---|---|---|
| Check exits 0 | `completed`, `completed_verified` | `passed` |
| Check fails, times out or hits a limit | `failed`, `verification_failed` | `failed` |
| No check, or no runner configured | `completed`, `completed_partial` | `not_run`, shown as "Completed, not checked" |
| Runner full | the job is tried again later | |
| Runner unreachable | `failed`, `retries_exhausted` | |

**The model's verdict is removed.** The graph no longer asks the model whether it passed. `completed_partial` already exists, so the lifecycle does not change.

**Stored.** Migration `0018` adds `tasks.check_script` and `tasks.check_output` (first 2,000 characters). Erasure removes both with the task; `prune` clears the output with the other outputs. The audit trail records that the check ran and its outcome, not its text or output.

## Consequences

- A `write` token can now run its own Python in the sandbox without an approval. The sandbox has no network or credentials.
- Without the runner, no task can be verified.
- A check is only as good as what it asserts.
- Earlier completed tasks keep the status they have, which came from the model's verdict.

## How it is checked

Tests for each row of the table, for the planted-module case and for the limits; API, CLI and browser tests for submitting and showing a check; a run with a real model; `tools/measure_quality.py` rerun with checks in place of the model's verdict.

## Left to the builder

Names, wording and layout, and the documents to update (API contract, OpenAPI, database, agent runtime, requirement statuses).
