# Results

One file for each run of `../run.py`. See [the description](../README.md).

## 2026-12-22, `qwen3:8b` on Ollama

11 of 15 passed, one run each, DevFlow 0.3.0 at commit `16aa1b5`, on Windows. The 5 tasks kept aside were not run. This is one local model once, not the measurement task 6.1 asks for (2 hosted models and 1 local, 3 runs each).

The 4 failed tasks were run again to see what the model did:

| Task | Second run |
|---|---|
| `refactor-split-module`, `refactor-tax-rate` | Failed. Changed nothing, and was reported `completed_verified` because the project's check passes on the unchanged code. Such a task now ends "not checked" (#108) |
| `tests-grade` | Failed. The tests it wrote expect behaviour the code does not have |
| `fix-shell-spaces` | Passed. In the first run its hidden check had a last step that could not fail; it failed on an earlier one. The check is repaired |
