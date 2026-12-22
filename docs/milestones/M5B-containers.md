# M5B. Commands in a container

**Goal:** the user can choose to run a task's commands in a container, so that code the agent wrote cannot read their other files or use the network without their leave. This closes the largest accepted risk ([T2](../THREAT_MODEL.md#3-threats)) for those who turn it on.

The owner moved this from after 1.0 to right after [M5](M5-desktop.md) on 2026-12-22. It comes before [M6](M6-release.md), so 1.0 has it.

**Not designed.** There are no tasks yet. First write the design and an ADR, get the owner's approval, and write tasks like those in M1 to M6.

## To decide first

| Question | Starting point |
|---|---|
| Docker, Podman, or one of them | |
| Where the image comes from | A project needs its own toolchain |
| Network for package installs | Setup needs it; checks often do not |
| Limits | [ADR 0009](../decisions/0009-tool-execution-sandbox.md) |
| Which release | |

Containers stay an option. Without one, DevFlow still works as [ADR 0021](../decisions/0021-worktrees-and-command-permission.md) says.
