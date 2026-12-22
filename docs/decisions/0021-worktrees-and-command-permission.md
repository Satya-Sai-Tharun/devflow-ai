# 0021. Git worktrees for isolation, permission for commands

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner, on an agent's recommendation
- **Supersedes:** 0009. **Amends:** 0010, by adding Decline, which refuses the command and lets the agent go on

## Context

ADR 0009 ran tools in a container with no network and asked before every write. That is safe, and it cannot build a real project: it has no dependencies, no toolchain and no repository. Asking before every write would also mean dozens of questions per task.

## Decision

1. **Each task works in its own Git worktree** on its own branch, outside the user's folder. The user's files do not change until they press Apply.
2. **File tools need no approval.** They reach only that worktree, and the user reviews the whole diff. Paths that leave it, `.git`, and files that look like secrets are refused.
3. **Commands need approval**, showing the exact command. The user can allow it once, always allow that exact command in this project, decline it and let the agent go on, or stop the task.
4. The project's own setup and check commands are typed by the user, who allows them by saving them.
5. **Commands run on the user's computer with the user's rights.** They get a time limit, an output limit and an environment without provider keys. Closing or cancelling ends the whole process tree.
6. Silence is never consent. An approval left for 7 days expires and nothing runs.

## The risk this accepts

**A worktree is not a sandbox.** Running a project's tests runs code the agent has just written, and that code can read the user's files and use the network. A malicious repository could steer the agent into writing harmful code that an allowed command then executes. The app states this when a command is first allowed. Container isolation for commands is planned as an option in [M5B](../milestones/M5B-containers.md), before 1.0 (moved from M7 by the owner, 2026-12-22).

## Alternatives considered

- **Containers by default.** Safer, but needs Docker on every computer and an image matching each project.
- **Operating system sandboxes by default.** Three different mechanisms, and package managers need broad access. Worth revisiting after 1.0.
- **Edit the user's folder directly.** No setup step, but the agent and the user collide, and undoing is hard.

## Consequences

- A new worktree has no installed dependencies, so a project may need a setup command such as `npm ci`.
- Uncommitted and untracked files are not in the worktree. The app says so when there are any. This also keeps an untracked `.env` away from the agent.

## Verification

[M3](../milestones/M3-workspace.md) and [M4](../milestones/M4-agent.md) task 4.3; security tests in [`TESTING.md`](../TESTING.md).
