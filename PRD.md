# Product requirements

**Status:** target for version 1.0. The owner accepted the direction and its [decisions](docs/decisions/README.md) on 2026-12-22.

## The product in one sentence

DevFlow is an open-source desktop app that completes coding tasks in your own repository with your own API key, and shows you tested changes to accept or refuse.

## Who it is for

A developer who has a Git repository and an API key, or a computer that can run a local model. They want to hand over a piece of work, do something else, and come back to a change they can judge quickly.

## Why they would choose it

1. **It cannot surprise your working folder.** Each task has its own copy, so you keep working while it runs.
2. **It proves its work.** Your checks run on the result, and the app separates "checks passed" from "not checked".
3. **It works with the provider you choose,** including a model on your own computer.
4. **You see what it costs,** and it stops at your limit.
5. **It survives being closed.** A task continues from its last saved step.

## Requirements

| ID | Requirement | Milestone |
|---|---|---|
| R1 | Install from one file per platform. Git is the only prerequisite | M6 |
| R2 | First start leads through adding a model, testing it and opening a project | M5 |
| R3 | Anthropic, OpenAI, Gemini, OpenRouter, Ollama, LM Studio and custom compatible addresses | M2 |
| R4 | Keys are kept in the system keychain and nowhere else | M1 |
| R5 | Open any Git repository, with suggested setup and check commands the user can edit | M3, M5 |
| R6 | Each task works in its own worktree and branch | M3 |
| R7 | The agent can list, read, search, edit, create and delete files, and run commands | M3, M4 |
| R8 | An unknown command waits for a decision: allow once, always allow, decline, or stop | M4 |
| R9 | The project's checks run on the result. Failures go back to the agent, at most 3 rounds | M4 |
| R10 | Live activity: what the agent says, does and is waiting for | M4, M5 |
| R11 | Review the diff by file, with the check results beside it | M5 |
| R12 | Apply to the working folder, keep as a branch, or discard | M3, M5 |
| R13 | Follow up on a finished task, in the same worktree | M4, M5 |
| R14 | Token and cost limits per task. Reaching one pauses the task | M4 |
| R15 | Cancel stops the model call and the running command | M4 |
| R16 | After a crash or restart, an unfinished task can be continued | M4 |
| R17 | The `devflow` command does the same work without the app | M4 |
| R18 | Deleting a task or project removes its data, worktree and branch | M3, M6 |
| R19 | The interface works by keyboard and screen reader, in light and dark | M5 |
| R20 | Signed updates, offered and never forced | M6 |

## Not in 1.0

- Accounts, teams, a server, a web app or mobile apps.
- Selling, proxying or bundling model access.
- Driving other coding agents.
- MCP servers, container isolation and pull requests. They are planned for [after 1.0](docs/milestones/M7-after-1.0.md).
- Pushing, merging or deploying without the user doing it.

## Accepted when

1. A person who has never seen DevFlow, with Git and an API key, goes from the download page to an applied change in their own repository without a terminal and without help. Five people try it; four succeed.
2. On the [evaluation set](docs/milestones/M6-release.md), results are published with model, cost and time for each task. The owner sets the pass mark after the first run.
3. No task ever changes the user's working folder before Apply. A test proves it for every way a task can end.
4. Killing the app at any step loses no more than the step in progress, and the task can continue.
5. No key appears in the database, the logs, the prompts, a command's environment or the diagnostics file.
6. The app never shows "checks passed" unless every configured check exited with 0 on the final change.

## How we will know it works

DevFlow sends no telemetry, so the measures are the evaluation set, the five-person test, and what people report: tasks applied without edits, issues opened by strangers, and contributors who return.
