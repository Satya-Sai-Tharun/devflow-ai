# Ollama Adapter Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: superpowers:executing-plans (native, one agent).

**Goal:** A task runs on a local Ollama model and returns a bounded final answer.

**Architecture:** A new adapter behind `Model`; the graph gains an `answer` node and a token count;
the worker records calls and stores the answer; the API serves it as `result.summary`.

**Tech Stack:** Python stdlib HTTP, LangGraph, PostgreSQL, Rust (SQLx, Axum).

**Spec:** `docs/superpowers/specs/2026-12-19-ollama-adapter-design.md`

## Global Constraints

- Mock is the default; the suite runs with no network beyond loopback and PostgreSQL.
- No new dependency. No prompt or reply in logs; only `tasks.answer` keeps model text.
- 10 steps, 200 characters per step, context 8192, output 2048, 40 000 tokens per task,
  180 s per call, 1 retry, 1 call at a time per process, answer 8000 characters.

## Review Focus

- Ollama cuts an over-long prompt silently: request `truncate: false`, fail `budget_exhausted`.
- A reasoning model emits thinking instead of an answer: send `think: false`.
- Model text with NUL or control characters must not break the database write.
- Cancel during a long call takes effect at the next node, not mid-call.
- Worker restarted mid-task must not lose the token count (it lives in graph state).

---

### Task 1: Migration, answer in the result, retention

**Files:** Create `backend/migrations/0011_model_calls.sql`; modify `backend/src/tasks.rs`,
`backend/src/retention.rs`; tests in `backend/tests/tasks_api.rs`, `backend/tests/retention.rs`.

**Produces:** `tasks.answer text CHECK (char_length(answer) <= 8000)`,
`tasks.answer_truncated boolean NOT NULL DEFAULT false`; table `model_calls(id, task_id
REFERENCES tasks ON DELETE CASCADE, attempt_id REFERENCES task_attempts, kind IN
('plan','execute','answer','verify'), provider, model, input_tokens, output_tokens, duration_ms,
outcome IN ('ok','error','timeout','invalid','over_limit'), created_at)`.

- [ ] Test `a_completed_task_with_an_answer_returns_it_as_the_summary`: `result.summary == answer`,
  `truncated` follows `answer_truncated`; the list response never contains the answer text.
- [ ] Test retention: an old finished task loses `answer` at the `outputs` window; `model_calls`
  rows go at the `steps` window and with the task; dry run counts them.
- [ ] See both fail, implement (`result()` prefers the column; new prune actions), see them pass.
- [ ] `cargo fmt --check`, clippy, `cargo test -- --include-ignored`; commit.

### Task 2: Graph

**Files:** modify `agent/devflow_agent/graph.py`, `agent/tests/test_graph.py`,
`agent/tests/test_worker.py` (subclasses of `MockModel`).

**Produces:**
```python
@dataclass(frozen=True)
class Call: kind: str; provider: str; model: str; input_tokens: int; output_tokens: int; duration_ms: int; outcome: str
class ModelError(Exception):  # .reason: 'retries_exhausted' | 'budget_exhausted'
class Model(Protocol):
    calls: list[Call]
    def plan(self, task: str) -> list[Step]
    def execute(self, task: str, step: Step, results: list[str]) -> str
    def answer(self, task: str, results: list[str]) -> str
    def verify(self, task: str, answer: str) -> bool
build_graph(model, checkpointer, *, max_steps=10, max_tokens=40_000)
```
`State` gains `answer: str` and `tokens: int`; nodes: last `execute` → `answer` → `verify`.

- [ ] Tests: `ModelError('retries_exhausted')` from `plan` gives that terminal reason; calls
  totalling over `max_tokens` give `budget_exhausted` and no further model call; the final state
  holds the answer `verify` saw. `MockModel.answer` returns `""`.
- [ ] Fail, implement, pass; Ruff, Pyright; commit.

### Task 3: Ollama adapter

**Files:** create `agent/devflow_agent/ollama.py`, `agent/tests/test_ollama.py` (fake
`ThreadingHTTPServer` on loopback).

**Consumes:** Task 2 types. **Produces:**
`OllamaModel(url: str, model: str, *, timeout: float = 180.0)`; `ValueError` for a host other
than `127.0.0.1`, `localhost`, `::1`, `host.docker.internal` or a scheme other than `http`.

- [ ] Request test: `stream: true`, `think: false`, `truncate: false`, `options.num_ctx == 8192`,
  `options.num_predict == 2048`, `format` schema on plan and verify.
- [ ] Failure tests: refused connection, 500, invalid JSON, wrong shape → one retry then
  `retries_exhausted`; 404 → no retry; trickling reply past `timeout` → `retries_exhausted`;
  `done_reason: "length"`, context error, over-long stream → `budget_exhausted`.
- [ ] Trust tests: a plan reply carrying `consequential`/permission text yields
  `consequential=False`; 11 steps or a 201-character step is invalid; empty answer verifies False
  without a call; NUL is removed from replies; `caplog` holds no prompt or reply text; two
  threads never have two requests open at once.
- [ ] One `Call` per attempt, failed ones included.
- [ ] Fail, implement (`urllib` opener with `ProxyHandler({})` and no redirects), pass; commit.

### Task 4: Worker

**Files:** modify `agent/devflow_agent/worker.py`, `compose.yaml`, `.env.example`,
`agent/tests/test_worker.py`.

**Produces:** `model_from_env(env: Mapping[str, str]) -> Callable[[], Model]`.

- [ ] Tests: default is mock; `ollama` without `DEVFLOW_OLLAMA_MODEL`, unknown provider or remote
  URL raise `ValueError`; a completed task stores the answer cut at 8000 with the flag; a failed
  task stores none; `model_calls` rows exist for good and failed runs; `sweep` deletes
  checkpoints of finished tasks and keeps those of running and `needs_approval` ones.
- [ ] Fail, implement (`answer` maps to stage `executing`; drain `model.calls` after each node and
  in `finally`), pass; Ruff, Pyright, full `pytest` on a migrated throwaway database; commit.

### Task 5: Real model, documents, merge

- [ ] Announce each size, pull candidates, run the same tasks on each, record GPU fit, tokens per
  second, JSON parse success in `docs/PERFORMANCE.md`; owner picks the model.
- [ ] End to end: API, worker, CLI on a throwaway database; then a missing model name fails
  honestly.
- [ ] Amend ADR 0006; record model and limits in ADR 0005; update `docs/AGENT_RUNTIME.md`,
  `docs/DATABASE.md`, `README.md`, `.agent-state/`; regenerate OpenAPI and types if changed.
- [ ] All pre-merge checks of the work order, docs validator, security review; merge into `dev`,
  delete the branch. No push.
