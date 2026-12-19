# Local model through Ollama

**Date:** 2026-12-19 · **Milestone:** 5 · **ADR:** 0005 · **Status:** awaiting owner approval

## Goal

A task runs end to end on a local model and gives the person a readable answer. A model that is
missing, slow or returns nonsense ends the task in an honest failed state. The mock stays the
default; tests need no network.

No tools yet: the model only produces text and changes nothing.

## Approaches

Calling Ollama: **stdlib HTTP (chosen by the owner)**, the `ollama` package (less parsing, one more
dependency), or `langchain-ollama` (fits LangGraph, large dependency tree).

Task result: **keep one bounded final answer (chosen by the owner)**, or keep counts only (no model
text stored, but useless until tools exist).

## Design

### Adapter (`agent/devflow_agent/ollama.py`)

- `Model` becomes: `plan(task)`, `execute(task, step, results)`, `answer(task, results)`,
  `verify(task, answer)`. `MockModel` follows.
- `POST /api/chat`, streamed, so the deadline and the size cap hold during a call.
- `plan` and `verify` ask for JSON through Ollama's `format` schema and validate it again: 1 to 10
  step descriptions of at most 200 characters; `{"passed": true|false}`.
- The code, never the model, sets `consequential`. With no tools every model step is `false`.
- Proxies and redirects are off. The URL host must be loopback or `host.docker.internal`.

### Configuration

`DEVFLOW_MODEL_PROVIDER` (`mock` default, or `ollama`), `DEVFLOW_OLLAMA_MODEL` (required for
`ollama`), `DEVFLOW_OLLAMA_URL` (default `http://127.0.0.1:11434`). An invalid value stops the
worker at start.

### Limits

| Limit | Value |
|---|---|
| Steps per task | 10 |
| Input / output tokens per call | 8192 context / 2048 output |
| Tokens per task | 40 000 |
| Time per call | 180 s; the 1800 s task deadline stays |
| Retries per call | 1, for connection errors, timeouts, 5xx and invalid JSON |
| Model calls at once | 1 per worker process |

A prompt that fills the context window fails the task instead of being silently cut.

### Failures

| Case | Terminal reason |
|---|---|
| Ollama unreachable, model missing, timeout, invalid JSON after the retry | `retries_exhausted` |
| Token, step, context or output cap | `budget_exhausted` |
| Verifier says no, or the answer is empty | `verification_failed` |

A missing model is not retried. No new transition or reason is needed.

### Storage (migration `0011`)

- `model_calls`: task, attempt, call kind, provider, model, input and output tokens, duration,
  outcome. No text. Pruned with `task_steps` (180 days).
- `tasks.answer`: at most 8000 characters; a longer one is cut and marked `truncated`. `prune`
  clears it 30 days after the task finished.
- `result.summary` is the answer when there is one, otherwise the event summary as today. The
  list, the event log and the logs never carry model text.
- Checkpoints hold step results while a task runs or waits for approval. The worker's sweep
  deletes the checkpoints of finished tasks.
- ADR 0006 gets an amendment: the final answer is a deliverable kept 30 days; prompts and raw
  replies are still not retained.

The web page and CLI already show `result.summary`; the web page renders it as plain text.

## Model choice

Measured, not assumed: two or three candidates on the same small task set, recording load size,
GPU fit, tokens per second and whether the JSON calls parse. Each download is announced first.

## Tests

A fake Ollama server on loopback covers: a good run; unreachable; missing model; slow; non-JSON;
wrong shape; over-long reply; token budget; a reply that claims permission; nothing logged or
stored beyond the list above. One manual run on the real model before merge.

## Not included

Hosted providers, tools, streaming text to the client, a circuit breaker across tasks (nothing
is paid for), redaction of the answer.
