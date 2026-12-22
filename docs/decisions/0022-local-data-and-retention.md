# 0022. Local data and retention

- **Status:** **Accepted** by the project owner, 2026-12-22
- **Date:** 2026-12-22
- **Deciders:** project owner, on an agent's recommendation
- **Supersedes:** 0006

## Context

ADR 0006 forbade storing raw prompts and replies because a server operator could read other people's. In a local app the only reader is the user, and a stopped task cannot continue without its conversation.

## Decision

1. Prompts, replies, tool output and check output are stored in the local database.
2. They stay until the user deletes the task or the project. Nothing expires by itself.
3. Deleting a task removes its rows, its worktree and its branch, unless the user kept the branch.
4. API keys are never stored in the database.
5. Logs hold IDs, codes, counts and durations. They never hold prompts, replies, file content, command output or keys.
6. The app sends nothing to the DevFlow project. A diagnostics file is made only on request, holds what logs may hold, and is shown before it is saved.

## Alternatives considered

- **Encrypt the database.** The key would sit in the same user account that the disk encryption of the operating system already protects.
- **Delete old tasks automatically.** Surprising in a local app; showing the disk space used is enough.

## Consequences

- Anyone who can read the user's account can read their tasks, as they can read the repositories.

## Verification

[M1](../milestones/M1-engine.md) task 1.5 and [M6](../milestones/M6-release.md) task 6.5.
