# M5B. Commands in a container

**Goal:** the user can choose to run a task's commands in a container, so that code the agent wrote cannot read their other files or use the network without their leave. This closes the largest accepted risk ([T2](../THREAT_MODEL.md#3-threats)) for those who turn it on.

The owner moved this from after 1.0 to right after [M5](M5-desktop.md) on 2026-12-22. It comes before [M6](M6-release.md), so 1.0 has it.

The design is [ADR 0024](../decisions/0024-commands-in-a-container.md), accepted by the owner on 2026-12-22.

Containers stay an option. Without one, DevFlow still works as [ADR 0021](../decisions/0021-worktrees-and-command-permission.md) says.

## 5B.1 The setting

**Files:** a migration; `engine/src/store/projects.rs`, `engine/src/app.rs`, `engine/src/wire.rs`, `cli/`.

**Tests first**
- [x] `the_image_is_saved_with_the_project`; `an_empty_image_means_no_container`.
- [x] `an_image_name_cannot_be_an_option`: a name that starts with `-` or holds a space is refused.

Done on 2026-12-23. The command line sets it with `--image`. Until 5B.2, a task of a project with an image stops before anything runs (`an_image_never_falls_back_to_this_computer`).

## 5B.2 Running one command inside

**Files:** create `engine/src/tools/container.rs`; change `engine/src/tools/command.rs`.

**Tests first** (with a real runtime, on Linux)
- [x] `a_file_outside_the_worktree_cannot_be_read`; `there_is_no_network`; `git_cannot_be_changed`.
- [x] `cancelling_leaves_no_container`; `the_time_limit_ends_the_container`.
- [x] `no_key_is_in_the_environment`.
- [x] `without_a_runtime_nothing_runs`.

**Build:** as points 2, 4, 7 and 8 of the record. A leftover container of a killed DevFlow is removed at the next start.

Done on 2026-12-23 in `engine/src/tools/container.rs`, run here with Docker on Windows. A folder that ignores letter case gives `.git` other names that the read-only mount does not cover, so the file is also checked and restored after each command. No task uses it yet; 5B.3 does, and removes leftover containers when a task next runs. Podman is not tried.

## 5B.3 Setup, and keeping what it installed

**Files:** `engine/src/runner.rs`, `engine/src/agent.rs`, `engine/src/checks.rs`.

**Tests first**
- [x] `setup_has_network_and_later_commands_do_not`.
- [x] `what_setup_installed_is_there_for_a_check`.
- [x] `the_task_image_is_removed_with_the_task`; `a_resumed_task_finds_its_image_or_runs_setup_again` (again without the network: the agent has worked on the files by then).

Done on 2026-12-23, run here with Docker on Windows. The image belongs to the task's copy, so a follow-up uses it too. Images of a deleted project, of a project whose image was cleared, and of tasks removed by age are not removed yet.

## 5B.4 Window, command line and documents

**Also:** the project setting that lets checks and agent commands use the network (point 5 of the record).

**Files:** `frontend/components/commands-form.tsx`, `cli/`, `docs/SECURITY.md`, `docs/THREAT_MODEL.md`, `docs/USER_GUIDE.md`, `ci.yml`.

**Tests first**
- [x] `the_first_allow_warning_says_whether_commands_are_contained`.

Done on 2026-12-23. The contained warning is shown once per opened task and is not saved, so it never stands in for the warning about the computer. The command line says where a command will run when it asks; it shows no first-allow warning, as before.

A copy made for a project with an image is checked out with LF line endings (issue #94). An image named after a task made its copy does not change that copy.

**Finished when:** on a computer with Docker and on one with Podman, a real task builds and tests a project inside, and a command that reads a file of the home folder fails.
