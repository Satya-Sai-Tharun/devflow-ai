# 0024. Commands in a container, as an option

- **Status:** **Proposed**
- **Date:** 2026-12-22
- **Deciders:** project owner (decision required); agent recommendation
- **Amends:** 0021, for projects that turn the option on
- **Related documents:** [M5B](../milestones/M5B-containers.md), [`THREAT_MODEL.md`](../THREAT_MODEL.md) (T2)

## Context

A command of a task runs on the user's computer with the user's rights. Code the agent wrote can then read the user's other files and use the network (T2). The owner wants an option that stops this before 1.0.

## Decision (proposed)

1. **Off by default, set per project.** The user types the name of an image, such as `node:24` or `rust:1`. An empty field means commands run as today. Only the user can set it: nothing a model or a repository says does (S4).
2. **Docker or Podman**, whichever the user has, called as a program with the same arguments. No client library.
3. **The image is the user's choice.** DevFlow ships none and builds no Dockerfile.
4. **Everything a task runs goes inside:** setup, checks and the agent's commands. If the runtime or the image is missing, the task stops with the reason. It never falls back to the computer itself.
5. **Network only for setup.** The setup command, which the user typed and which runs before the agent changes anything, has network. Checks and agent commands run with `--network none`. A project setting can allow network for them too.
6. **One container per command**, removed when it ends, so ending it ends its whole process tree (S10). After setup, the setup container is committed to an image for that task, and later commands start from it. Installed packages are kept that way. The image is removed with the task.
7. **Mounts:** the task's worktree, read and write, and the worktree's `.git` file, read-only. Nothing else: not the user's folder, their home, or the runtime's socket. Git commands therefore do not work inside.
8. **Limits:** 4 GB of memory, 512 processes, all capabilities dropped, `no-new-privileges`, and the user's own user id on Linux. Time and output limits stay as they are.
9. **Permission does not change.** A command still needs to be saved or approved (S3).
10. **Release:** 1.0.

## What it does not protect

- A flaw that lets a program leave the container.
- The worktree: the code can change any file in it. The user reviews the diff, but ignored files are not in the diff.
- What the user runs after Apply, on their own computer.
- Setup: it has network, and it runs the install scripts of the project's dependencies.
- A runtime that runs as root on Linux (rootful Docker): the container's limits are then the only barrier.

## Alternatives considered

- **Docker only.** Less to test. Leaves out users who have only Podman.
- **One container for the whole task, with `exec`.** Keeps caches without committing, but ending the `exec` client does not end the processes inside.
- **An image DevFlow ships.** No single image holds every toolchain, and it would have to be published and updated.
- **A Dockerfile from the repository.** Lets the repository decide what runs with network.
- **Operating system sandboxes.** As in [0021](0021-worktrees-and-command-permission.md): three mechanisms.

## Consequences

- The user needs a runtime and an image that fits the project. Setup must install into the worktree or the image, not expect tools of the computer.
- Dependencies built in the container are for Linux and cannot be used outside it.
- On Windows and macOS a mounted folder is slower, and line endings can break shell scripts.
- Tests that need a runtime run in CI on Linux only.

## Verification

Tests with a real runtime: a command cannot read a file outside the worktree or open a connection; it cannot change `.git`; cancelling leaves no container; a key set on the computer is not in the environment; without a runtime the command does not run at all; a link in the worktree to a file outside it is refused by the file tools.

## For the owner to decide

The questions of M5B, each answered above by a recommendation: the runtime (point 2), the image (3), network (5), limits (8) and release (10).
