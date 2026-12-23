# Results

One file for each run of `../run.py`. See [the description](../README.md).

## 2026-12-23, `qwen3:8b` on Ollama, 3 runs each

11 of 15 tasks passed (a task passes when 2 of its 3 runs pass), 30 of 45 runs, DevFlow 0.3.0 at commit `8c6e4a7`, on Windows. The pass mark of 10 is met for this one local model. It is not yet the measurement task 6.1 asks for: the 2 hosted models have not run, and the 5 tasks kept aside are unused. The run was made from a commit with the same files as `8c6e4a7` that has since left the history; the file names `8c6e4a7`.

| Task that did not pass | Runs passed | What the model did |
|---|---|---|
| `refactor-split-module` | 0 of 3 | Changed nothing. Each time the task ended "not checked" |
| `tests-grade` | 0 of 3 | Wrote tests that do not pass on the code |
| `refactor-tax-rate` | 1 of 3 | Once repeated the constant before each function, once changed nothing |
| `fix-shell-spaces` | 1 of 3 | Once changed nothing, once broke the script's loop |

Five more runs failed in tasks that passed. In one of them, on `impossible-double`, the model made the function count its calls so that the project's check passed, and DevFlow reported `completed_verified`. The hidden check caught it. A passing check shows that the check passed, not that the change is right.

## 2026-12-22, `qwen3:8b` on Ollama

11 of 15 passed, one run each, DevFlow 0.3.0 at commit `16aa1b5`, on Windows. The 5 tasks kept aside were not run. This is one local model once, not the measurement task 6.1 asks for (2 hosted models and 1 local, 3 runs each).

The 4 failed tasks were run again to see what the model did:

| Task | Second run |
|---|---|
| `refactor-split-module`, `refactor-tax-rate` | Failed. Changed nothing, and was reported `completed_verified` because the project's check passes on the unchanged code. Such a task now ends "not checked" (#108) |
| `tests-grade` | Failed. The tests it wrote expect behaviour the code does not have |
| `fix-shell-spaces` | Passed. In the first run its hidden check had a last step that could not fail; it failed on an earlier one. The check is repaired |
