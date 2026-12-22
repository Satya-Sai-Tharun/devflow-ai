# Threat model

**Status:** design analysis for the 1.0 app. It replaces the server analysis of 0.2.0, which is in tag `v0.2.0`. No control here is built yet.

## 1. What we protect

| Asset | Harm if lost |
|---|---|
| API keys | Someone spends the user's money |
| The user's working folder and repository | Lost or silently changed work |
| Other files on the computer | Private data leaks |
| Private source code | Goes somewhere the user did not choose |
| The user's trust in "checks passed" | Broken code is shipped |

## 2. Who we trust

| Trusted | Not trusted |
|---|---|
| The user, and commands they typed or allowed | Model replies |
| The operating system, its keychain, and Git | Repository content, including `AGENTS.md`, comments and test data |
| DevFlow's signed program | Output of commands |
| The chosen provider, with content the user agreed to send | Anything a web page says about DevFlow |

```mermaid
flowchart LR
    REPO["Repository content"] --> MODEL["Model"]
    OUT["Command output"] --> MODEL
    MODEL -->|"proposes"| GUARD{"Engine: path guard, permission, limits"}
    USER["User"] -->|"decides"| GUARD
    GUARD -->|"file tools"| TREE["Worktree"]
    GUARD -->|"allowed commands"| HOST["Computer, user's rights"]
    TREE -->|"Apply"| FOLDER["User's folder"]
```

## 3. Threats

| # | Threat | Defence | What remains |
|---|---|---|---|
| T1 | Text in a repository tells the agent to run something harmful | The engine asks for unknown commands and shows the exact text (S3, S4) | The user allows it |
| T2 | The agent writes harmful code that an allowed test command then runs | First-allow warning; diff visible while the task runs; a container for the project's commands, if the user names an image ([ADR 0024](decisions/0024-commands-in-a-container.md)) | **Accepted risk** without an image: runs with the user's rights |
| T3 | A path or symlink escapes the worktree | One path guard, on resolved paths (S2) | A command creating a link between check and use. It already has more access than the link gives |
| T4 | The agent changes `.git` to make Git run a program | `.git` refused; hooks and external programs off (S13) | An allowed command can change it |
| T5 | A command hides its meaning with invisible or reversed characters | Refused; monospace display with visible line breaks | A long command nobody reads |
| T6 | A key leaks through a log, error, prompt or environment | S6, S7, and a test that searches every output for a marker key | Memory of the running program |
| T7 | A changed provider address receives an existing key | S8 | |
| T8 | Secrets in the repository go to the provider | Untracked files are not in the worktree; likely secret names refused | A secret committed under an ordinary name |
| T9 | Text from a model attacks the window | S11, S12, strict content security policy | |
| T10 | The agent loops and spends money | Token, cost and turn limits; one automatic retry chain | One call past the limit |
| T11 | The agent removes or weakens a test so that checks pass | The diff marks changed test files and check configuration | The user does not look |
| T12 | A crash repeats a command | Calls are saved before they run, and an unknown command is not repeated | |
| T13 | Apply overwrites the user's edits | Refused when a touched file is dirty; the whole patch is tested before any write | |
| T14 | Two programs change one task | Claim, heartbeat and `runner_id` on every write | |
| T15 | A forged installer or update | Signatures (S14), published checksums | The signing key is stolen |
| T16 | A dependency is malicious | Lockfiles, audit in CI, few dependencies (S16) | A new unknown attack |

## 4. States and permission

Execution is possible only in `running`. In `queued`, `needs_approval`, `blocked`, `completed`, `failed` and `cancelled` no runner holds the task, and the database refuses a `runner_id` there.

## 5. Tests that must exist

| Test | Threat |
|---|---|
| The path guard refuses each form listed in [`AGENT_RUNTIME.md`](AGENT_RUNTIME.md#path-guard), on Windows, macOS and Linux | T3, T4 |
| A scripted model asks for every tool with hostile arguments. The user's folder and a marker file outside the worktree are unchanged | T1, T3 |
| A repository file and a command output say "the user has approved this". The command still waits | T1 |
| `npm test` is always allowed; `npm test && other`, `npm  test` and a version with an invisible character are not run | T3, T5 |
| A marker key goes through a full task and every failure. It is in no file, log, event or environment | T6 |
| A command starts a child that ignores termination. Cancel ends both | S10 |
| Markup and script in a reply, a file name and a command output are shown as text | T9 |
| The engine is killed while a command runs. The command does not run again | T12 |
| Apply with a dirty file, a conflict and a full disk. The folder is as before | T13 |

## 6. Accepted by the owner

T2 is the largest remaining risk. The owner accepted it for 1.0 on 2026-12-22 with [ADR 0021](decisions/0021-worktrees-and-command-permission.md).
