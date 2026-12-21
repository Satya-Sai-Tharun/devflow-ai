# Tool Gateway and Sandbox Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (native, one agent).

**Goal:** A task can read, write and run Python in a throwaway container, with approval for writes and runs.

**Architecture:** A gateway module in the worker checks every call; a separate runner process is
the only Docker caller; the graph loops model, gate, approval, tool.

**Tech Stack:** Python stdlib, Docker CLI, LangGraph, PostgreSQL, Rust, Next.js.

**Spec:** `docs/superpowers/specs/2026-12-20-tool-sandbox-design.md`

## Global Constraints

- Tools: `read_file`, `write_file`, `run_python` only. Content 64 KiB, path 200 characters.
- 5 calls per step, 40 per task, 60 s per call, 64 KiB output, 8 sandboxes, 25 h lifetime.
- No new dependency. No file content in logs, events or lists. No shell.

## Review Focus

- The script is changed after approval: run the approved bytes, never re-read the file.
- Docker restarts mid-task: the task fails, never continues on an empty workspace.
- LangGraph's recursion limit ends a long task: set it explicitly.
- A viewer of the workspace must not see another user's approval content.
- Windows: the runner must pass paths and content without shell or newline translation.

### Task 1: Gateway (`agent/devflow_agent/tools.py`, `agent/tests/test_tools.py`)

**Produces:** `ToolCall(tool, args)`, `Denied(Exception)`, `check(tool: object, args: object) ->
ToolCall`, `consequential(call) -> bool`, `describe(call) -> str` (name, path, byte count, no
content), `digest(call) -> str` (SHA-256), `wrap(tool, output) -> str` (untrusted delimiter with
`<` escaped), `RunnerClient(url, token)` with `run(task: str, call, *, new: bool) -> tuple[bool,
str]`, `sandboxes() -> list[str]`, `remove(task)`; `ToolDown(ModelError)` with
`retries_exhausted`.

- [ ] Tests: unknown tool, extra or missing or non-string argument, `..`, absolute, backslash,
  drive letter, NUL, long path, non-`.py` run, over-size content are denied; only loopback or
  `host.docker.internal` runner URLs; an unreachable runner or `410` raises `ToolDown`.
- [ ] See fail, implement, pass, commit.

### Task 2: Runner (`agent/devflow_agent/runner.py`, `agent/tests/test_runner.py`)

**Produces:** `serve(address, token, docker="docker")`; `POST /v1/call {task, tool, args, new}` →
`{"ok": bool, "output": str}` (`410` when `new` is false and the sandbox is gone), `GET
/v1/sandboxes`, `DELETE /v1/sandboxes/<32 hex>`. `run_python` takes `args.content`, the approved
source, on stdin to `python -`.

- [ ] Tests without Docker: wrong or missing token, short token refused at start, bad task ID,
  bad arguments never reach Docker, exact `docker run` flags.
- [ ] Tests with real Docker (marked, skipped when unavailable): write and read back, traversal,
  symlink out, no network, read-only root, non-root, no socket, memory, process, time and output
  limits, disk limit, lost sandbox, ninth sandbox refused, removal.
- [ ] See fail, implement, pass, commit.

### Task 3: Workflow (`graph.py`, `ollama.py`, their tests)

**Consumes:** Task 1. **Produces:** `build_graph(..., tools: RunnerClient | None = None)`;
`Model.act(task, step, results, observations) -> str | tuple[object, object]` (result, or tool and
arguments); state keys `pending`, `observations`, `used_sandbox`, `tool_calls`, `invocations`
(`{tool, digest, outcome, ms}` of the last node); the interrupt value gains `detail` and `scope`.
Without tools the graph behaves as today.

- [ ] Tests: read runs without approval; write and run pause with the full content as `detail`;
  rejection runs nothing; the run uses the approved bytes; a denied call is reported back and
  counted; 6th call in a step and 41st in a task give `budget_exhausted`; output claiming
  approval changes nothing; ten steps with tools finish without a recursion error.
- [ ] Fail, implement, pass, commit.

### Task 4: Worker, API, web

**Files:** `worker.py`, `backend/migrations/0012_approval_detail.sql` (`approvals.detail text`,
at most 140000 characters), `backend/src/tasks.rs`, `schema.rs`, `retention.rs`,
`docs/openapi.json`, `frontend/app/task/task-view.tsx`, `.env.example`, `compose.yaml`.

- [ ] Tests: the pause stores `detail` and scope `sandbox:<tool>`; one `audit_events` row per
  call (actor `tool`, outcome `success`, `denied` or `error`); sandbox removed when a task
  finishes; `pending_approval.detail` shown to members, hidden from a viewer of another's task;
  `prune` clears it at the outputs window; the web shows it as plain text.
- [ ] Settings: `DEVFLOW_RUNNER_URL`, `DEVFLOW_RUNNER_TOKEN`; without the URL there are no tools.
- [ ] Fail, implement, pass, regenerate OpenAPI and types, commit.

### Task 5: Verify, document, merge

- [ ] End to end with the real model, runner and CLI approvals.
- [ ] Every ADR 0009 verification item has a named test; security review of the branch; fix findings.
- [ ] ADR 0009, `AGENT_RUNTIME.md`, `THREAT_MODEL.md`, `README.md`, `.agent-state/`; all checks;
  merge into `dev`; delete the branch. No push.
