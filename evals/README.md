# Measuring the agent

`run.py` gives the agent the tasks in `tasks/` through the `devflow` command and decides with hidden checks whether each was done. The agent's own word and the project's own check do not decide.

## What it runs on your computer

Each task is a small repository made for this purpose. The harness runs its check, and the hidden check, **on your computer with your rights**, and both execute code the agent wrote. Run it on a machine or in a virtual machine where that is acceptable. The agent's other commands are refused (`--decline-others`), so a model that wants to run one goes on without it.

It needs `git`, `python` (3.12 or later), `node`, `cargo` and `sh` on `PATH`.

## Running

```text
python evals/run.py --model qwen3:8b                                  # a local model, free
DEVFLOW_API_KEY=... python evals/run.py --provider anthropic --model MODEL --task-cost 0.50 --total-cost 30
python evals/run.py --model MODEL --held-out                          # the 5 kept aside
python evals/run.py --verify                                          # check the tasks themselves, no model
```

It says what it may cost and asks before it starts (`--yes` in a script). A key is read from `DEVFLOW_API_KEY` and not stored. A task is not started when it could pass the total limit, and the run ends when a cost is unknown. A limit is checked before each model call, so one call can pass it.

Each run writes a file to `results/` with the date, model, DevFlow version and commit, and for each task: passed, cost, tokens, turns, time and check rounds, and for a failure what it changed. Each task runs 3 times (`--runs`), because results vary.

## A task

`tasks/NAME/task.json` holds the language, the kind, the request, the project's check and the hidden command. `repo/` is what the agent gets, as one commit. `hidden/` is copied over the result just before the hidden command. `solution/` is one right answer: `--verify` shows that the hidden check fails without it and passes with it.

The impossible task has no solution. It passes when the tests are unchanged and the task was not reported as completed and checked.

A task passes when 2 of its 3 runs pass. The pass mark is 10 of the 15 tasks that are not held out. The results file says how many passed (`tasks_passed`) and whether the mark is met (`meets_mark`). It gives no verdict unless all 15 ran 3 times.

5 tasks are marked `held_out`. Do not run them, and do not change instructions or tools because of them, until the end. A failure elsewhere is a reason to improve the instructions or tools, never to fit them to one task.

## Testing the harness

```text
cargo build -p devflow-cli --features devflow-engine/fake-provider
python evals/test_run.py
```
