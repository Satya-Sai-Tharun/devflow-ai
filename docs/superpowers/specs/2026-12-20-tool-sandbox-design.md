# Tool gateway and sandbox

**Date:** 2026-12-20 · **Milestone:** 7 · **ADR:** 0009 · **Status:** approved by the owner and built on 2026-12-20

## Goal

A task can write files and run its own Python in a throwaway sandbox, with a person approving
every write and run. Model output never widens what is allowed.

Not goals: repositories or local folders as input, downloading the files afterwards, network
access, untrusted third-party code, MCP.

## Approaches

Who calls Docker: **a separate runner (chosen)**, the worker itself (model-handling code would
hold root-equivalent access), or the runner inside Compose (socket mounted into a container).

Where files live: **a memory filesystem inside one long-lived container per task (proposed)**, or
a Docker volume per task with a container per call. A volume has no size limit on this host, so
one script could fill the disk.

## Parts

### Gateway (`agent/devflow_agent/tools.py`, in the worker)

A fixed registry; anything else is denied.

| Tool | Arguments | Approval |
|---|---|---|
| `read_file` | `path` | no |
| `write_file` | `path`, `content` (at most 64 KiB) | yes |
| `run_python` | `path` (a `.py` file) | yes |

- Exact argument names and types; a path is relative, at most 200 characters, with no `..`.
- At most 5 calls per step and 40 per task.
- One `audit_events` row per call: actor `tool`, tool name, argument digest, outcome, duration.
- A result goes back to the model cut to 64 KiB and marked as untrusted data.

### Workflow

A step becomes a loop: the model replies (as JSON) with one tool call or the step's result. A
consequential call pauses at the existing approval gate, bound to that exact call. A rejection
fails the task, as today.

### Runner (`agent/devflow_agent/runner.py`, its own process on this machine)

- The only code that calls Docker. Listens on `127.0.0.1`; needs `DEVFLOW_RUNNER_TOKEN`
  (32 characters or more). Accepts a task ID, one of the three tools and its arguments, or
  "remove this task's sandbox". It checks the arguments again and builds every Docker flag itself.
- One container per task: `--network none --read-only --user 65534:65534 --cap-drop ALL
  --security-opt no-new-privileges --memory 512m --memory-swap 512m --pids-limit 64 --cpus 1`,
  a 64 MiB memory filesystem at `/workspace`, no host mount, no socket, image pinned by digest.
- Calls run through `docker exec`; file content travels on stdin, never on a command line.
- 60 s per call, 64 KiB of captured output. At most 8 sandboxes at once; any older than 25 hours
  is removed.

### Approval content

The approver must see what they approve. The API adds `pending_approval.detail` (the path and the
full content to be written, or the script to be run); web and CLI show it as plain text. Events
and lists keep a short summary without content. `prune` clears the stored detail 30 days after
the task finished.

## Failures

| Case | Outcome |
|---|---|
| Unknown tool, bad arguments | denied, audited; the model is told and may try again within its limits |
| Script fails, times out or exceeds a limit | an error result for the model |
| Runner or Docker unreachable, sandbox lost | the task fails `retries_exhausted` |
| Call limit reached | `budget_exhausted` |

Without `DEVFLOW_RUNNER_URL` the worker offers no tools and behaves as today.

## Risks

- A container escape reaches the host; accepted for your own code only (ADR 0009).
- A redelivered job may run an approved call a second time; it stays inside the sandbox.
- A process left behind by a timed-out script lives until the task ends, inside the same limits.
- A sandbox holds its memory while its task waits for approval.

## Tests

Gateway and runner with a fake Docker; then against real Docker: path traversal, symlink out of
the workspace, network access, memory, process, time and output limits, unwritable root
filesystem, a planted file that asks for more permission, and every "Verification" item of
ADR 0009. A security review before merging.
