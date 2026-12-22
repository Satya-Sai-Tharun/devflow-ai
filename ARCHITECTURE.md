# Architecture

**Status:** target for 1.0. [What exists today](#8-from-020-to-this) is at the end. Decisions and their reasons are in [`docs/decisions/`](docs/decisions/README.md).

## 1. The whole system

```mermaid
flowchart TB
    subgraph computer["The user's computer"]
        UI["Desktop window (Next.js, React)"]
        SHELL["Desktop shell (Tauri, Rust)"]
        CLI["devflow command (Rust)"]
        ENGINE["Engine library (Rust)"]
        DB[("SQLite file")]
        KEYS[("System keychain")]
        TREE["Task worktrees"]
        REPO["The user's repository"]
    end
    MODEL["Model provider, remote or local"]
    UI -->|"commands and events"| SHELL
    SHELL --> ENGINE
    CLI --> ENGINE
    ENGINE --> DB
    ENGINE --> KEYS
    ENGINE -->|"files, git, commands"| TREE
    TREE -->|"only on Apply"| REPO
    ENGINE -->|"HTTPS"| MODEL
```

One program, one database file, one folder of worktrees. There is no server and no background service. The desktop app and the CLI are two faces of the same engine.

## 2. Principles

1. **The user's folder is theirs.** Only Apply writes to it.
2. **Save first, then act.** A tool call is stored before it runs and its result right after, so a crash leaves a known state.
3. **One place changes task state:** `engine/src/task.rs` decides, `engine/src/store/tasks.rs` writes.
4. **The model proposes and the engine decides.** Paths, commands and limits are checked in Rust, never by asking the model to behave.
5. **Report what happened.** Checks pass by exit code. Unknown is shown as unknown.
6. **Few parts.** A trait exists only where there are two real implementations.

## 3. Code layout

```text
devflow-ai/
├── Cargo.toml               workspace: engine, cli, frontend/src-tauri
├── engine/
│   ├── migrations/          SQLite schema
│   ├── prompts/             the agent's instructions, as text files
│   ├── src/
│   │   ├── lib.rs           Engine: the only way in for the app and the CLI
│   │   ├── error.rs         Error, with a stable code for each case
│   │   ├── task.rs          states, reasons and legal transitions; no I/O
│   │   ├── store/           SQL, one file per group of tables
│   │   ├── secrets.rs       keychain
│   │   ├── provider/        neutral types, sse, anthropic, openai, fake, prices
│   │   ├── repo/            git calls, worktrees, diff, apply
│   │   ├── tools/           path guard, file tools, search, command runner
│   │   ├── runner.rs        claim, heartbeat, cancel, recovery
│   │   ├── agent.rs         the loop: model, tools, checks
│   │   └── permission.rs    which commands may run
│   └── tests/
├── cli/                     argument parsing and terminal output only
├── frontend/                the window's pages and components
│   └── src-tauri/           thin commands that call the engine
├── evals/                   evaluation tasks and their results
├── docs/
└── backend/, agent/         version 0.2.0, frozen, removed in M5
```

Dependencies point one way: `frontend` → `src-tauri` → `engine`, and `cli` → `engine`. The engine knows neither.

## 4. Parts

| Part | Does | Does not |
|---|---|---|
| **Desktop window** | Shows state, collects input | Decide rules, see an API key after it is entered |
| **Desktop shell** | Turns [commands](docs/API_CONTRACTS.md) into engine calls, forwards events | Hold business rules |
| **CLI** | The same through a terminal | Hold business rules |
| **Store** | Transactions and queries on SQLite | Decide which transitions are legal |
| **Providers** | Turn the neutral conversation into a provider's format and back, streaming | Know about tasks |
| **Repo** | Worktrees, commits, diffs, apply, by running `git` | Touch the user's folder, except in Apply |
| **Tools** | Check arguments and paths, act inside the worktree | Decide permission |
| **Runner** | Claims tasks, keeps the heartbeat, handles cancel and recovery | Know how the agent thinks |
| **Agent** | The model loop, checks, repair rounds, context size | Write SQL |

[`docs/AGENT_RUNTIME.md`](docs/AGENT_RUNTIME.md) specifies the last five.

## 5. How a task runs

```mermaid
sequenceDiagram
    actor User
    participant App
    participant Engine
    participant Model
    User->>App: Prompt, Start
    App->>Engine: create_task
    Engine-->>App: task, queued
    Engine->>Engine: claim, create worktree, run setup
    loop Until the agent is finished
        Engine->>Model: conversation and tools
        Model-->>Engine: text and tool calls
        Engine->>Engine: save, check, run, save result
        opt Command not allowed yet
            Engine-->>App: needs_approval
            User->>App: Allow, decline or stop
            App->>Engine: decide_approval
        end
    end
    Engine->>Engine: run checks, commit on the task branch
    Engine-->>App: completed, diff, checks, cost
    User->>App: Apply
    App->>Engine: apply_changes
```

**States:** `queued`, `running`, `needs_approval`, `blocked`, `completed`, `failed`, `cancelled`. [`SPEC.md`](SPEC.md#2-task-lifecycle) owns their meaning and transitions.

**Claiming.** A free engine claims the oldest unheld task by writing its `runner_id` in one `UPDATE`. It refreshes `heartbeat_at` every 5 seconds. Every later write names the `runner_id`; if no row matches, that runner stops without writing.

**Waiting for approval.** The runner saves the question, lets go of the claim and stops. The decision puts the task back within reach of any engine. A task that waited a second and one that waited two days through a restart take the same path.

**Crashing.** Any engine that finds a `running` task with a heartbeat older than 30 seconds marks it `blocked` with `interrupted`. The user continues it. It does not restart by itself, because a command may have been half done and model calls cost money.

**Cancelling.** The app sets `cancel_requested_at`. The runner sees it within a second, drops the model call, ends the process tree and records `cancelled`. A task nobody holds is cancelled at once.

## 6. What leaves the computer

| To | What | When |
|---|---|---|
| The chosen model provider | Prompt, file content the agent reads, command and check output | While a task runs |
| The same provider | A request for its model list | Test connection, model picker |
| The update feed | A version check | Only if the user turns updates on |

Nothing else. [`docs/SECURITY.md`](docs/SECURITY.md) lists the rules, and [`docs/THREAT_MODEL.md`](docs/THREAT_MODEL.md) the threats behind them.

## 7. Technology

| Choice | Why |
|---|---|
| Rust, Tokio | One fast program, already used here |
| SQLite through SQLx | A file instead of a server ([ADR 0020](docs/decisions/0020-sqlite-storage.md)) |
| `reqwest` with rustls | Streaming, and dropping the request cancels it |
| `git` command | Behaves as the user's own Git does, including credentials and line endings |
| Tauri 2 | Small installers, and the shell exists already |
| Next.js static export, shadcn/ui | The current screens and design system carry over |
| `ts-rs` | TypeScript types generated from the engine's own |

## 8. From 0.2.0 to this

| 0.2.0 | Becomes |
|---|---|
| `backend/src/task.rs` | `engine/src/task.rs`, with new reasons |
| Rest of `backend/`: HTTP API, accounts, tokens, roles, PostgreSQL | Removed |
| `agent/`: Python, LangGraph, container runner | Rewritten in the engine. Its crash, approval and cancel tests are the checklist |
| `cli/`: HTTP client | Rewritten on the engine |
| `frontend/`: components, tokens, status badge, approval panel | Kept and extended |
| `frontend/`: sign-in, tokens, connect and files pages | Removed |
| `frontend/src-tauri/`: remote client | Replaced by engine commands |
| `compose.yaml`, Dockerfiles, `start-dev.bat` | Removed |

Until M5 finishes, both exist. Do not extend the old code.
