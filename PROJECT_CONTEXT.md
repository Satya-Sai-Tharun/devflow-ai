# Project context

Start here. Five minutes, then go to the document for your subject.

## What this project is

DevFlow is an open-source desktop app and command line tool. A user adds their own API key, opens a Git repository and describes a change. DevFlow's agent makes the change on a separate copy, runs the project's checks, and shows a diff to apply or refuse. Everything runs on the user's computer.

DevFlow's engine is a library, so other projects can use it.

## Where things stand

The engine, the command line and the window are in this repository: `engine/`, `cli/` and `frontend/`. Nothing is released yet; [`PLAN.md`](PLAN.md) has what is left.

Version 0.2.0, a server with a web app, was removed on 2026-12-22. Tag `v0.2.0` keeps all of it.

## Why it changed

Version 0.2.0 had a careful task engine around an agent that could not do the job. A new user needed Docker, passwords, a migration, an account and a second program, and then could not point it at their code. The owner decided on 2026-12-22 to rebuild it as a product that anyone can download and use.

## Words we use

| Word | Meaning |
|---|---|
| Project | A Git repository the user opened in DevFlow |
| Task | One piece of work: a prompt and everything that follows |
| Provider | Where the model runs, with its address and key |
| Worktree | The task's own copy of the project, made by `git worktree` |
| Base commit | The commit a task started from |
| Check | A command that proves a change works. Exit code 0 passes |
| Round | One run of all checks |
| Approval | The question about one command |
| Command rule | A command the user always allows in one project |
| Change set | What a task changed, and what the user did with it |
| Runner | The engine process that holds a task |
| Follow-up | A new task that continues a finished one in the same worktree |

## Task states

`queued`, `running`, `needs_approval`, `blocked`, then one of `completed`, `failed`, `cancelled`. [`SPEC.md`](SPEC.md#2-task-lifecycle) defines them.

## What to read

| You will | Read |
|---|---|
| Work on anything | [`AGENTS.md`](AGENTS.md), then your task in [`docs/milestones/`](docs/milestones/README.md) |
| Work on the engine | [`ARCHITECTURE.md`](ARCHITECTURE.md), [`docs/AGENT_RUNTIME.md`](docs/AGENT_RUNTIME.md), [`docs/DATABASE.md`](docs/DATABASE.md) |
| Work on the window | [`docs/API_CONTRACTS.md`](docs/API_CONTRACTS.md), [`Design-system.md`](Design-system.md) |
| Touch files, commands, keys or approvals | [`docs/SECURITY.md`](docs/SECURITY.md), [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) |
| Look for something else | [`docs/DOCUMENTATION_INDEX.md`](docs/DOCUMENTATION_INDEX.md) |

## Open questions for the owner

1. Signing certificates and the update key, before M6.
2. The pass mark for the evaluation set, after its first run.
