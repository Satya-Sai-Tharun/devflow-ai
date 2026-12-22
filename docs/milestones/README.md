# Milestones

[`PLAN.md`](../../PLAN.md) has the order and status. Each file here has the tasks.

| File | Tasks | Needs |
|---|---|---|
| [M0 Alignment](M0-alignment.md) | 3 | The owner |
| [M1 Engine foundation](M1-engine.md) | 5 | M0 |
| [M2 Providers](M2-providers.md) | 5 | M1 |
| [M3 Workspace and tools](M3-workspace.md) | 6 | M1 |
| [M4 Agent and command line](M4-agent.md) | 8 | M2, M3 |
| [M5 Desktop app](M5-desktop.md) | 8 | M4 |
| [M5B Commands in a container](M5B-containers.md) | 4, **Proposed** | M5 |
| [M6 Release](M6-release.md) | 6 | M5B |
| [M7 After 1.0](M7-after-1.0.md) | outlines | M6 |

## How a task is written

- **Goal:** what is true afterwards.
- **Files:** what to create or change.
- **Interface:** the names and types that later tasks use. Keep them exactly.
- **Tests first:** each test's name and what it asserts. Write them before the code.
- **Build:** decisions already made. Everything else is yours.
- **Check:** what to run or try, and what must happen.

The working rules are in [`AGENTS.md`](../../AGENTS.md#doing-a-milestone-task).

## Starting a coding agent on a task

Use one new session per task and paste this, with the number changed:

```text
Read AGENTS.md, PROJECT_CONTEXT.md and docs/milestones/README.md.
Then do task 1.1 in docs/milestones/M1-engine.md, and only that task.

First tell me in a few lines: what the task needs from earlier tasks and
whether that code exists, which files you will touch, and any question the
documents do not answer. If there is no question, go on.

Write the listed tests first and show that they fail for the right reason.
Then write the code, run every command under "Check" and in docs/TESTING.md,
and report the real results. Do not commit or push. Finish with the handoff
that AGENTS.md describes.
```

After each task, review the diff in a second new session:

```text
Review the uncommitted changes against task 1.1 in docs/milestones/M1-engine.md,
CODE_STYLE.md and docs/SECURITY.md. Look for behaviour the task asks for that
is missing, tests that would pass with broken code, and anything outside the
task. Run the tests yourself. List problems by severity with file and line.
Do not change files.
```

Review these tasks most carefully, because a mistake there harms the user: 1.5, 3.3, 3.5, 3.6, 4.3 and 4.6.
