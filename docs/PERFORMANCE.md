# Performance Budgets and Measurement

## Objective
Make DevFlow AI responsive without conflating web/API latency with model or tool execution time.

## Initial targets
| Metric | Target |
|---|---:|
| Lightweight/cached API read p95 | < 100 ms |
| Database-backed API read p95 | < 200 ms |
| Task submission p95 | < 200 ms |
| INP | ≤ 200 ms |
| LCP | ≤ 2.5 s |
| UI animation | Aim for 60 FPS |

These are engineering budgets, not claims of current performance.

## Required timing breakdown
Capture:
- API server processing time.
- Database query and pool wait time.
- Queue dispatch and queue wait.
- Worker startup and graph stage durations.
- LLM provider latency.
- Tool/MCP latency.
- Verification duration.
- Total end-to-end task duration.

## Backend tactics
- Return promptly after durable task acceptance and dispatch intent.
- Execute long-running graphs in a worker.
- Use async I/O correctly; isolate CPU-heavy work.
- Bound worker concurrency, timeouts, retries, and output sizes.
- Use connection pools and query indexes based on evidence.
- Cache only when invalidation is explicit.
- Trace slow paths and monitor queue depth, failures, and pool saturation.

## Frontend tactics
- Prefer Server Components for static content.
- Lazy-load expensive editors and visualizations.
- Keep client bundles small and avoid duplicate state.
- Batch noisy SSE events and update only affected components.
- Use skeletons and immediate action feedback.
- Prefer transform/opacity animations and respect reduced motion.
- Avoid expensive effects on frequently updated panels.

## Server cost and native app measures
Record these once the features exist; no targets are set and none has been measured:
- Resident memory and CPU of the API and worker, idle and under load.
- Container image size.
- App download size and cold start time on each platform.
- Model tokens and cost per completed task.

## Benchmark protocol
Record runtime, OS, hardware, dependency versions, workload, concurrency, warm/cold status, duration, percentiles, and command. Compare results before and after a change. Report p50/p95/p99 and error rates. Test a representative workload; do not use a single local request as proof of production performance.

## Measurements

### API reads and submission, local, 2026-12-19

These are **local** results from one development machine, with the load generator on the same machine. They are not production performance.

| Scenario | Virtual users | Requests/s | p50 | p95 | p99 | Errors |
|---|---:|---:|---:|---:|---:|---:|
| `POST /api/v1/tasks` | 10 | 2,008 | 4.72 ms | 5.84 ms | 7.22 ms | 0 of 120,560 |
| `POST /api/v1/tasks` | 50 | 2,049 | 23.61 ms | 28.6 ms | 35.65 ms | 0 of 122,978 |
| `GET /api/v1/tasks/{task_id}` | 10 | 6,570 | 1.39 ms | 1.94 ms | 2.46 ms | 0 of 394,241 |
| `GET /api/v1/tasks/{task_id}` | 50 | 6,542 | 7.36 ms | 9.1 ms | 11.05 ms | 0 of 392,586 |
| `GET /api/v1/tasks` (20 per page) | 10 | 7,170 | 1.26 ms | 1.82 ms | 2.33 ms | 0 of 430,236 |
| `GET /api/v1/tasks` (20 per page) | 50 | 7,218 | 6.6 ms | 8.51 ms | 10.95 ms | 0 of 433,162 |

- Environment: Windows 11 Home, AMD Ryzen 7 260, Docker Desktop (engine 29.6.2) with 16 CPUs and 7.4 GiB; release build of the API at commit `52a9216`; PostgreSQL 17.11 with default settings; database pool of 10 connections; k6 2.4.0 on the same Compose network.
- Workload: one user, one bearer token, no pause between requests, 60 s per row, run in the order submit, get, list, so reads ran with about 243,000 tasks stored. `get` reads the same task every time. No warm-up was run or excluded.
- **The worker was not running**, so this measures acceptance only: nothing consumed the outbox. Login, the event stream, cancellation and approval were not measured.
- Every row is inside the p95 budgets above (200 ms for database reads and submission).

Command, against a throwaway Compose project (it creates tasks), once per `MODE` (`submit`, `get`, `list`) and `VUS` (`10`, `50`), with `TOKEN` holding a write token:

```bash
docker run --rm -i --network devflow-loadtest_default -e TOKEN -e MODE=submit -e VUS=10 grafana/k6:latest run - < tools/loadtest.js
```

### Queue wait and worker throughput, local, 2026-12-19

Local results with the **mock model**, whose steps do no work: they measure the platform's own overhead, not task execution time. One run of each.

| Scenario | Tasks | Queue wait p50 | p95 | p99 | Run p50 | p95 | p99 | Completed per second | Not completed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Drain: all queued, then the worker starts | 1,000 | 22,973 ms | 27,270 ms | 27,738 ms | 55 ms | 70 ms | 87 ms | 59.8 | 0 |
| Paced: idle worker, one submission per 0.5 s on average | 120 | 962 ms | 1,906 ms | 1,977 ms | 48 ms | 73 ms | 79 ms | 2.1 (arrival rate) | 0 |

After migration `0008` wakes idle workers on a new job (same setup, commit `23a6695` plus that change):

| Scenario | Tasks | Queue wait p50 | p95 | p99 | Run p50 | p95 | p99 | Completed per second | Not completed |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Drain | 1,000 | 23,387 ms | 27,141 ms | 27,517 ms | 56 ms | 71 ms | 95 ms | 58.7 | 0 |
| Paced | 120 | 11 ms | 25 ms | 31 ms | 32 ms | 40 ms | 47 ms | 1.7 (arrival rate) | 0 |

Submission throughput with many concurrent clients was not re-measured: `NOTIFY` takes a database-wide lock at commit, so repeat the load test above before relying on those figures.

- Queue wait is `started_at - created_at`; run is `finished_at - started_at`. Drain queue wait is mostly the wait behind the backlog, including the time to submit it.
- Before the change, an idle worker only polled every 2 s (`POLL_SECONDS`), which is what the first paced queue wait shows.
- Environment: Windows 11 Home, AMD Ryzen 7 260 (16 logical CPUs); release build of the API at commit `23a6695`; one worker process with 4 job threads on Python 3.12.13; PostgreSQL 17.11 with default settings in Docker Desktop; API, worker and load script on the host.
- Not measured: more than one worker process, pool saturation, warm-up effects, a real model, the UI.

Commands, against a throwaway database with one user: `python tools/measure_worker.py submit 1000` before starting `python -m devflow_agent.worker` (drain), or `submit 120 0.5` after it (paced), then `python tools/measure_worker.py report`; `python` is the one in `agent/.venv`, with `TOKEN`, `BASE_URL` and `DEVFLOW_DATABASE_URL` set. Since the submission limit was added, start the API with `DEVFLOW_SUBMIT_LIMIT_PER_MINUTE=1000000` to repeat this or the load test below.

### Milestone 9 run, local, 2026-12-21

Local results from one development machine (Windows 11, AMD Ryzen 7 260, Docker Desktop 29.6.2, PostgreSQL 17 in Docker, database pool 10). The release API and worker ran on the host and k6 in a container, so **these are not comparable with the 2026-12-19 tables**, where the API ran beside the database. One run of each.

| `POST /api/v1/tasks` | Virtual users | Requests/s | p50 | p95 | p99 | Errors |
|---|---:|---:|---:|---:|---:|---:|
| One user, before the fix below (60 s) | 10 | 120 | 82 ms | 96 ms | 111 ms | 0 |
| One user, before the fix below (60 s) | 50 | 110 | 438 ms | 578 ms | 645 ms | 0 |
| One user, after (30 s) | 10 | 84 | 116 ms | 139 ms | 150 ms | 0 |
| One user, after (30 s) | 50 | 82 | 597 ms | 679 ms | 711 ms | 0 |
| 50 users, after (30 s) | 10 | 581 | 17 ms | 20 ms | 24 ms | 0 |
| 50 users, after (30 s) | 50 | 590 | 83 ms | 99 ms | 109 ms | 0 |

| Read, one user (60 s) | Virtual users | Requests/s | p50 | p95 | p99 |
|---|---:|---:|---:|---:|---:|
| `GET /api/v1/tasks/{task_id}` | 10 | 1,481 | 6.4 ms | 8.7 ms | 10.2 ms |
| `GET /api/v1/tasks/{task_id}` | 50 | 1,452 | 33 ms | 44 ms | 53 ms |
| `GET /api/v1/tasks` | 10 | 1,292 | 7.1 ms | 10.9 ms | 14.1 ms |
| `GET /api/v1/tasks` | 50 | 1,352 | 35 ms | 47 ms | 61 ms |

- **One user's submissions run one at a time** (a lock per user, which the rate limit needs), so one user with 50 parallel submissions is outside the 200 ms budget. The default limit is 60 a minute per user; the runs raised it.
- **Fixed:** each queued submission held a database connection, so one user could take the whole pool. A test showed another user's task list unanswered for 2 s. A user now waits before taking a connection, which costs that one user throughput.
- Pool: all 10 connections were open in every run; 9 were active while one user submitted before the fix, 0 to 2 during reads.

| Worker (mock model, one process, 4 job threads) | Tasks | Queue wait p50 | p95 | p99 | Run p50 | p95 | Completed per second |
|---|---:|---:|---:|---:|---:|---:|---:|
| Drain | 1,000 | 26,581 ms | 28,675 ms | 28,985 ms | 86 ms | 111 ms | 37.2 |
| Paced | 120 | 13 ms | 20 ms | 29 ms | 40 ms | 54 ms | 2.1 (arrival rate) |

- **Failure recovery:** the worker was killed with 4 tasks running and another started at once. All 400 tasks completed; the 4 took about 302 s, the time for their lease to expire.
- **Real model** (`qwen2.5-coder:7b`, 5 tasks): run p50 39.5 s, max 48 s; 4 completed, 1 failed verification. Median and slowest call: plan 1.4 s and 9.2 s, execute 0.4 s and 5.5 s, answer 0.5 s and 4.1 s, verify 0.2 s and 0.3 s.

| Web app, Chromium 161, 1280×800, API on the same machine | CPU | CPU slowed 4× |
|---|---:|---:|
| LCP, task list, median of 5 | 72 ms | 268 ms |
| LCP, task page, median of 5 | 64 ms | 268 ms |
| LCP, new task, median of 5 | 28 ms | 76 ms |
| Worst interaction while typing and submitting | 32 ms | 32 ms |
| Task list scroll (headless) | 61 frames/s, worst frame 17 ms | the same |

- The interaction figure is one short session, not a field INP. No network delay was simulated.
- Not measured: tool latency, more than one worker process, stream load, sign-in, a remote server.
- Commands: `tools/loadtest.js` and `tools/measure_worker.py` as above; the wrapper scripts that started the servers and the browser probe are not in the repository.

### Web app size (2026-12-19)

`npm run build` in `frontend/` (Windows 11, Node 24, Next 16.5.3): the JavaScript and CSS that a page refers to, including the `nomodule` polyfill, fonts excluded, total 618 kB (192 kB gzipped) for `out/index.html` and 629 kB (196 kB gzipped) for `out/task/index.html`. The empty shell measured 597 kB (186 kB gzipped) by the same rule. The build writes a gzip copy of each text file and the API serves it to clients that accept gzip, so a browser receives the smaller figure; API responses are not compressed. LCP and interaction times are in the 2026-12-21 run above.

### Local models through the workflow, 2026-12-19

One run of five short text tasks per model through the real workflow graph and the Ollama adapter, one call at a time, no database. **Completed** means the model's own verifier passed it: answer quality was not judged.

| Model | Completed | Calls accepted | Median task | Slowest task | Output tokens/s | Memory on GPU |
|---|---:|---:|---:|---:|---:|---:|
| `qwen3:8b` | 5 of 5 | 58 of 58 | 12.8 s | 128.1 s | 15.8 | 6.2 GB |
| `qwen2.5-coder:7b` | 5 of 5 | 53 of 53 | 8.8 s | 31.7 s | 33.8 | 5.0 GB |
| `qwen3:4b` | 2 of 5 | 28 of 31 | 41.9 s | 110.7 s | 68.6 | 3.8 GB |

- Environment: Windows 11 Home, AMD Ryzen 7 260, NVIDIA RTX 5050 Laptop GPU (8 GB), Ollama 0.40.24, context 8192, output cap 2048; every model ran fully on the GPU.
- The slowest task of the first two models was their first, so it includes loading the model. No warm-up was excluded.
- `qwen3:4b` failed three tasks on the token or output caps.
- The first two often planned the maximum of 10 steps for a small task, which is most of their time.
- Command: a temporary script calling `build_graph(OllamaModel(url, name), InMemorySaver())` once per task; it is not in the repository. Five tasks are too few for percentiles.

## Tool latency, local, 2026-12-21

Environment: Windows 11 (16 logical CPUs), Docker 29.6.2, PostgreSQL 17 in a container, one caller at a time (concurrency 1), runner and database on the same machine. Command, from `agent/`: `DEVFLOW_DATABASE_URL=<throwaway database> uv run python ../tools/measure_tools.py`. One run, about a minute.

| Operation | Calls | p50 | p95 | Max |
|---|---|---|---|---|
| `write_file` | 50 | 222 ms | 240 ms | 254 ms |
| `read_file` | 50 | 230 ms | 271 ms | 278 ms |
| `run_python` (one `print`) | 50 | 252 ms | 284 ms | 291 ms |
| MCP call, a new container each | 30 | 525 ms | 635 ms | 637 ms |
| `search_files`, 20 MiB workspace, three words | 100 | 34 ms | 88 ms | 89 ms |

The first write, which starts the sandbox, took 463 ms. The `docker exec` or `docker run` start dominates the container tools. These are measurements, not budgets; concurrent tool load was not measured.

## Answer quality and cost with a local model, 2026-12-21

Environment: Windows 11, AMD Ryzen 7 260, Ollama on the same machine, PostgreSQL 17 in a container. Workload: 22 whole tasks over 12 small files, each asking the model to search and answer; 18 have an answer in the files and 4 do not. One task at a time (concurrency 1), one run for each model, about 4 minutes each. Command, from `agent/`: `DEVFLOW_DATABASE_URL=<throwaway database> uv run python ../tools/measure_quality.py qwen2.5-coder:7b qwen3:8b`.

| | `qwen2.5-coder:7b` | `qwen3:8b` |
|---|---|---|
| Answerable: correct | 18 of 18 | 16 of 18 |
| Answerable: wrong but passed verification | 0 | 2 |
| Unanswerable: said it was not there | 4 of 4 | 4 of 4 |
| Unanswerable: also passed verification | 1 of 4 | 1 of 4 |
| Time per task, p50 / p95 / max | 10.3 / 15.7 / 17.2 s | 10.8 / 20.2 / 21.6 s |
| Median model calls, searches | 15, 6 | 15, 2 |
| Median tokens in, out | 3108, 427 | 3272, 426 |

The run scored one `qwen3:8b` reply ("not explicitly mentioned") as wrong; it is counted as correct above, and the script's pattern was widened. A local model has no price per call, so cost is time and tokens. The files and questions are small and written by the author, so these numbers do not predict quality on real workspaces. Two limits show: a correct "it is not in the files" usually fails verification, and the first model repeats searches that already succeeded.

### With executed checks instead of the model's verdict, 2026-12-21

Same environment, files, questions and concurrency; one run for each model. Each task carried a check for the expected pattern, run in the sandbox (SR-20), so "verified" is a check's exit status. Command, from `agent/`: `PYTHONPATH=. DEVFLOW_DATABASE_URL=<throwaway database> uv run python ../tools/measure_quality.py qwen2.5-coder:7b qwen3:8b`.

| | `qwen2.5-coder:7b` | `qwen3:8b` |
|---|---|---|
| Answerable: correct and verified | 17 of 18 | 18 of 18 |
| Unanswerable: correct and verified | 4 of 4 | 3 of 4 |
| Wrong but verified | 0 | 0 |
| Time per task, p50 / p95 / max | 13.5 / 16.0 / 17.8 s | 11.4 / 15.4 / 17.6 s |
| Median model calls, searches | 16, 7 | 13, 2 |
| Median tokens in, out | 3740, 529 | 3195, 436 |

Both wrong answers failed their check: one "not found" for a fact that was there, and one invented cloud provider. "Verified" now agrees with "correct" by construction, because the check asks the same question the script scores; the run shows that the check runs and decides, not how good a check a person will write. The correct "not in the files" replies that the model's verdict usually rejected now pass.

### Real-model MCP tasks

Six tasks with `qwen2.5-coder:7b` and a stub MCP server, three with each of two prompts, approving every call: 2 completed verified with the right answer, 1 completed verified with a wrong answer, and 3 failed verification. The model often repeated a call that had succeeded, and each repeat asked for approval again.
