# Plan

The order of work to version 1.0. Each milestone has a file with tasks written so that one person or one coding agent can finish each without knowing the rest.

| Milestone | When it is done, a user can | Release | Status |
|---|---|---|---|
| [M0 Alignment](docs/milestones/M0-alignment.md) | (nothing new) Decisions are made and old branches are sorted | | In progress: 0.1 to 0.3 done; `engine (ubuntu-latest)`, `engine (windows-latest)` and `engine (macos-latest)` are not yet required checks |
| [M1 Engine foundation](docs/milestones/M1-engine.md) | (nothing new) Tasks, projects and keys can be stored safely | | In progress: 1.1 to 1.5 merged; CI passes on three systems; the `DATABASE.md` check is open |
| [M2 Providers](docs/milestones/M2-providers.md) | (nothing new) The engine can talk to every supported model | | In progress: 2.1 to 2.5 merged; CI passes on three systems; no hosted provider answered with a real key yet |
| [M3 Workspace and tools](docs/milestones/M3-workspace.md) | (nothing new) The engine can change and test code in isolation | | In progress: 3.1 to 3.6 merged; CI passes on three systems |
| [M4 Agent and command line](docs/milestones/M4-agent.md) | **Complete a real task in their repository from a terminal** | 0.3.0 | Tasks 4.1 to 4.8 merged; "Finished when" still open |
| [M5 Desktop app](docs/milestones/M5-desktop.md) | **Do everything in a window** | 0.4.0 | In progress: 5.1 to 5.8 done; "Finished when" still open |
| [M5B Commands in a container](docs/milestones/M5B-containers.md) | Keep the agent's commands away from the rest of their computer | | In progress: 5B.1 to 5B.4 done, "Finished when" open; designed ([ADR 0024](docs/decisions/0024-commands-in-a-container.md)) |
| [M6 Release](docs/milestones/M6-release.md) | **Download, install and trust it** | 1.0.0 | In progress: 6.4, 6.5 and the 6.1 harness done; hosted-model results and 6.2 onward need the owner or are not started |
| [M7 After 1.0](docs/milestones/M7-after-1.0.md) | MCP, pull requests | 1.x | Not designed |

```mermaid
flowchart LR
    M0 --> M1
    M1 --> M2
    M1 --> M3
    M2 --> M4
    M3 --> M4
    M4 --> M5
    M5 --> M5B
    M5B --> M6
    M6 --> M7
```

M2 and M3 do not depend on each other.

## Rules

1. A milestone is done when every task is done and its **Finished when** list was checked by hand, with the date and result written there.
2. The first useful product is M4. If time is short, cut from M5 and M6 before cutting quality there.
3. New ideas go to M7, not into a running milestone.
4. Status changes here and in [`.agent-state/CURRENT.md`](.agent-state/CURRENT.md) in the same pull request as the work.
5. Releases need the owner's authorization ([`docs/DEPLOYMENT.md`](docs/DEPLOYMENT.md)).

## Largest risks

| Risk | What we do about it |
|---|---|
| The agent is not good enough | Usable from the terminal in M4, measured in M6 task 6.1. Try real tasks by hand from the first day it runs |
| Commands behave differently on Windows | CI on three systems from M1; process code is its own task (3.5) |
| Setup in a new worktree is slow | Measured in M3. Follow-ups reuse the worktree |
| Running commands without a sandbox | Plain warning, exact-match rules, containers in M5B |
| Signing takes long to arrange | The first release ships unsigned; certificates come later |

The milestones of version 0.2.0 are in tag `v0.2.0`.
