# Requirements Traceability

**Purpose:** Map every product requirement to the architecture that satisfies it, the test that will prove it, and the evidence required — so no requirement is silently dropped and no test is claimed without evidence.

**Status of this document:** Reviewed against the tests on `dev` on 2026-12-21. Much of the product is built; a row stays `Partial` until its whole requirement has evidence, and none has been independently verified.

The repository layout and local Compose workflow are developer infrastructure. They do not mark any product requirement below as met.

**Authoritative sources:** `PRD.md` (requirement text), `SPEC.md` (lifecycle and contract semantics), `ARCHITECTURE.md` (components). This document adds only the mapping and evidence expectations; where it appears to conflict with a source document, the source document wins.

---

## How to read this table

| Column | Meaning |
|---|---|
| **Req** | Requirement ID from `PRD.md` |
| **Requirement** | Condensed text; `PRD.md` is authoritative |
| **Components** | Where the behavior will be implemented |
| **Authoritative spec** | Document that defines the behavior in detail |
| **Required tests** | Test types that must exist before the requirement can be claimed met |
| **Evidence required** | Artifact that proves the requirement is satisfied |
| **Milestone** | Delivering milestone per `PLAN.md` |

**Evidence status legend:** `Not started` / `Partial` / `Met`. A `Partial` row names the local evidence and what is missing. No row is `Met`: passing CI alone does not meet a requirement, and accepting one as met is the owner's decision.

---

## Functional requirements

### PR-001 — Task submission

| Field | Detail |
|---|---|
| **Requirement** | Authenticated clients can submit a task and receive `202 Accepted` plus a stable task identifier after durable acceptance. |
| **Components** | Axum task routes; task domain; PostgreSQL `tasks` + `outbox`; CLI submit command; dashboard create form |
| **Authoritative spec** | `SPEC.md` § `POST /api/v1/tasks`; `docs/API_CONTRACTS.md` § 4.1 |
| **Required tests** | Unit: task creation invariants. Integration: `202` + stable ID returned; malformed payload rejected; unauthenticated rejected; **durable acceptance** — task and outbox row committed in one transaction; crash between commit and dispatch still executes the task. |
| **Evidence required** | Integration test output; the recorded commit→dispatch crash-recovery test result |
| **Milestone** | 3 (API), dependency on 5 (dispatch) |
| **Evidence status** | Partial: submission commits the task and dispatch intent together (`submission_commits_the_task_with_its_dispatch_intent`, `a_repeated_key_never_creates_a_second_task` in `backend/tests/tasks_api.rs`) and the worker consumes it; no dashboard, no crash-between-commit-and-dispatch test |

### PR-002 — Task inspection

| Field | Detail |
|---|---|
| **Requirement** | Clients can retrieve the authoritative task state, timestamps, attempts, and permitted result details. |
| **Components** | Axum task routes; PostgreSQL `tasks`, `task_attempts`; dashboard detail view; CLI status command |
| **Authoritative spec** | `SPEC.md` § `GET /api/v1/tasks/{task_id}`; `docs/API_CONTRACTS.md` § 4.2 |
| **Required tests** | Integration: snapshot matches persisted state; authorization enforced; cross-tenant access denied identically to not-found; internal sequential key never exposed. |
| **Evidence required** | Integration test output including the ID-exposure assertion |
| **Milestone** | 3 |
| **Evidence status** | Partial: state, timestamps and membership checks (`another_workspace_looks_like_no_task_at_all` in `backend/tests/tasks_api.rs`); the result summary of a completed task is returned (`a_completed_task_returns_only_its_summary_and_verification`); attempt history is not |

### PR-003 — Lifecycle integrity

| Field | Detail |
|---|---|
| **Requirement** | State transitions are validated centrally; invalid transitions are rejected and tested. |
| **Components** | Task domain (single transition function); PostgreSQL constraints as backstop |
| **Authoritative spec** | `SPEC.md` § Task lifecycle |
| **Required tests** | Unit: every allowed transition succeeds; **every disallowed transition is rejected**; terminal states cannot be reopened; blocked/needs_approval paths; actor/timestamp/from/to/reason recorded. |
| **Evidence required** | Unit test output covering the full transition matrix |
| **Milestone** | 2 |
| **Evidence status** | Partial: `backend/tests/task.rs` checks every state pair and terminal reason, and the worker's edges against it; the worker writes state itself |

### PR-004 — Shared API

| Field | Detail |
|---|---|
| **Requirement** | Dashboard and CLI use the same API contract and authorization rules. |
| **Components** | OpenAPI contract; generated/shared types; CLI HTTP client; dashboard API client |
| **Authoritative spec** | `ARCHITECTURE.md` § CLI; `docs/API_CONTRACTS.md` § 8.4 |
| **Required tests** | Integration: the same request issued from CLI and dashboard yields equivalent results; CLI contains no duplicated domain logic (review + no direct DB access from CLI). |
| **Evidence required** | Contract-generation step in CI; parity integration test output |
| **Milestone** | 3–4 |
| **Evidence status** | Partial: the API and the `devflow` CLI (`the_cli_drives_the_api` in `cli/tests/cli.rs`); the web app uses the same API; `docs/openapi.json` is generated from the handlers and checked by `the_committed_openapi_document_matches_the_code`; the web types are generated from it (`npm run typecheck` fails on drift); the CLI reads bodies untyped |

### PR-005 — Background execution

| Field | Detail |
|---|---|
| **Requirement** | Long-running agent workflows execute in a worker, independent of HTTP request lifetime. |
| **Components** | Worker process; dispatcher; orchestrator; agent adapters |
| **Authoritative spec** | `ARCHITECTURE.md` § Worker and orchestrator; `docs/AGENT_RUNTIME.md` |
| **Required tests** | Integration: submission returns before graph completion; worker consumes and completes the task; **API restart mid-task does not affect execution**; worker crash → lease expiry → reclaim → completion. |
| **Evidence required** | Integration test output; recorded evidence that no HTTP handler awaits graph execution |
| **Milestone** | 5 |
| **Evidence status** | Partial: `test_a_queued_task_runs_to_completed` and `test_an_expired_lease_is_reclaimed` in `agent/tests/test_worker.py`; mock model only; an API restart mid-task was checked once by hand on 2026-12-19, with no automated test |

### PR-006 — Progress events

| Field | Detail |
|---|---|
| **Requirement** | Clients can receive task progress via SSE and recover by fetching the current task snapshot. |
| **Components** | SSE endpoint; persisted events; dashboard stream client; CLI follow command |
| **Authoritative spec** | `SPEC.md` § `GET /api/v1/tasks/{task_id}/events`; `docs/API_CONTRACTS.md` § 7 |
| **Required tests** | Integration: events delivered with monotonic IDs; `Last-Event-ID` reconnect replays missed events; snapshot fetch reconciles state after reconnect; authorization enforced at connect **and** reconnect; heartbeat observed on idle. |
| **Evidence required** | Integration test output for reconnect and replay |
| **Milestone** | 6 |
| **Evidence status** | Partial: snapshot, replay, resume and re-authorization tests in `backend/tests/tasks_api.rs`; stage progress (`a_running_task_reports_its_stage`, `test_the_stage_is_stored_while_each_step_runs`), web follower tests in `frontend/lib/follow.test.ts`; heartbeat on idle (`an_idle_stream_sends_a_heartbeat`); no percentage |

### PR-007 — Approval

| Field | Detail |
|---|---|
| **Requirement** | Tasks can pause for an explicit human decision before configured consequential operations. |
| **Components** | Approval endpoint; graph checkpoint pause/resume; tool gateway gate; dashboard approval UI |
| **Authoritative spec** | `SPEC.md` § `POST /api/v1/tasks/{task_id}/approval`; `docs/API_CONTRACTS.md` § 6; `docs/AGENT_RUNTIME.md` |
| **Required tests** | Integration: task pauses in `needs_approval`; **rejection transitions to `failed` with `terminal_reason=approval_rejected`**; **expiry transitions to `failed` with `terminal_reason=approval_expired`**; approval accepted only when a decision is pending; **unauthorized approver rejected**; **a tool call or model output cannot satisfy an approval**; **an expired approval permits no action and cannot resume the task**; approval is single-use and bound to its scope and state version; approval cannot be bypassed via the CLI path. |
| **Evidence required** | Integration + adversarial test output; recorded approval audit record |
| **Milestone** | 6–7 |
| **Evidence status** | Partial: `approval_resumes_once_and_cannot_be_changed` and `rejection_fails_the_task_and_replays` in `backend/tests/tasks_api.rs`, `test_the_sweep_expires_an_overdue_gate` in `agent/tests/test_worker.py`; the only gated step is a demonstration with no side effect |

### PR-008 — Cancellation and timeout

| Field | Detail |
|---|---|
| **Requirement** | Supported tasks can be cancelled; deadlines and timeout outcomes are visible. |
| **Components** | Cancel endpoint; worker cancellation checks; deadlines/budget enforcement; task state |
| **Authoritative spec** | `SPEC.md` § cancel; `docs/API_CONTRACTS.md` § 5; `docs/AGENT_RUNTIME.md` § cancellation |
| **Required tests** | Integration: requested vs worker-confirmed cancellation are distinguishable; repeated cancel is idempotent; cancel on a terminal task is handled explicitly; timeout produces an honest distinguishable outcome. |
| **Evidence required** | Integration test output for both cancellation phases and timeout |
| **Milestone** | 6 |
| **Evidence status** | Partial: requested and confirmed cancellation are distinct (`cancelling_a_running_task_only_records_the_request` in `backend/tests/tasks_api.rs`, `test_a_cancel_requested_mid_run_stops_before_the_next_step` in `agent/tests/test_worker.py`); a running task past its deadline fails with `budget_exhausted` (`test_the_sweep_fails_a_task_that_has_run_past_its_deadline`, `test_a_run_that_passes_its_deadline_stops_before_the_next_step`); a hung step keeps its thread |

### PR-009 — Verification

| Field | Detail |
|---|---|
| **Requirement** | Workflow results include verification status and test evidence when checks are run. |
| **Components** | Graph `verify` stage; verification result records; task result payload |
| **Authoritative spec** | `docs/AGENT_RUNTIME.md` § stages and evaluation |
| **Required tests** | Integration: verification pass and fail both recorded; a task cannot report `completed` in the "verified success" sense without a verification outcome; missing verification is surfaced, not silently treated as success. |
| **Evidence required** | Integration test output; a sample recorded verification result |
| **Milestone** | 5 |
| **Evidence status** | Partial: the submitter's check is run and its outcome recorded (`test_the_check_is_run_and_its_outcome_recorded` in `agent/tests/test_worker.py`, `backend/tests/tasks_api.rs`, `frontend/e2e/task.spec.ts`); one check per task, so no per-check evidence |

### PR-010 — Tool governance

| Field | Detail |
|---|---|
| **Requirement** | Tool/MCP execution is allowlisted, validated, bounded, permissioned, and audited. |
| **Components** | Tool gateway; tool registry; sandbox; audit writer; MCP adapters |
| **Authoritative spec** | `docs/SECURITY.md`; `docs/THREAT_MODEL.md`; `docs/decisions/0009-tool-execution-sandbox.md` |
| **Required tests** | Integration: unregistered tool refused even when the model requests it; arguments schema-validated; timeout/output/memory limits enforced; sandbox write-scope enforced; egress default-deny verified; denials audited. Adversarial: prompt injection in repository content cannot trigger a privileged action. |
| **Evidence required** | Integration + adversarial test output; audit record samples |
| **Milestone** | 7 |
| **Evidence status** | Partial: deny-by-default gateway, sandboxed tools, approval and audit (`agent/tests/test_tools.py`, `test_runner.py`, `test_tool_graph.py`, `test_mcp.py`); tools are not scoped per task or stage |

### PR-011 — Recovery

| Field | Detail |
|---|---|
| **Requirement** | Worker errors, retries, duplicate deliveries, and restarts do not silently corrupt lifecycle state. |
| **Components** | Outbox dispatcher; leases; idempotent step handlers; retry/backoff; dead-letter |
| **Authoritative spec** | `docs/decisions/0002-durable-job-dispatch.md`; `docs/AGENT_RUNTIME.md` § failure handling |
| **Required tests** | Integration: duplicate delivery produces exactly one effective transition; worker kill mid-job → reclaim → completion; retry exhaustion → dead-letter, never silent drop; checkpoint resume correctness; graceful shutdown releases leases. |
| **Evidence required** | Fault-injection test output; recorded at-least-once behaviour (never claimed as exactly-once) |
| **Milestone** | 5 |
| **Evidence status** | Partial: claim, lease, dead-letter, replay and worker-kill tests in `agent/tests/test_worker.py`; a killed node runs again, which is harmless only while no step has a side effect |

### PR-012 — Observability

| Field | Detail |
|---|---|
| **Requirement** | Logs and metrics correlate API requests, tasks, attempts, workflow stages, and tool calls without leaking secrets. |
| **Components** | Structured logging; correlation IDs; metrics; tracing |
| **Authoritative spec** | `ARCHITECTURE.md` § 8; `docs/AGENT_RUNTIME.md` § observability |
| **Required tests** | Unit: redaction removes secret-shaped values from log/audit payloads. Integration: correlation ID propagates API→queue→worker→tool. Review: no secret material in logs. |
| **Evidence required** | Redaction unit test output; a traced task spanning all components |
| **Milestone** | 5, extended through 9 |
| **Evidence status** | Partial: every API response carries `X-Request-ID` (`every_task_route_requires_a_session` in `backend/tests/tasks_api.rs`); the submission ID reaches the task, the audit rows and the worker log (`the_request_id_is_stored_with_the_task_and_its_audit_rows`, `test_the_submission_request_id_reaches_the_worker_log_and_audit`); token-gated API metrics (`metrics_need_the_token_and_report_the_queue_and_requests`); no worker metrics, spans or tool-call correlation; `backend/tests/logging.rs` and `test_a_model_that_raises_ends_failed` check that the database password and model error text are not logged; there is no redaction layer for log or audit payloads |

### PR-013 — Performance

| Field | Detail |
|---|---|
| **Requirement** | The project measures API latency, UI responsiveness, queue wait, and task execution separately. |
| **Components** | Instrumentation; benchmark tooling; timing breakdown |
| **Authoritative spec** | `docs/PERFORMANCE.md` (authoritative budgets and protocol) |
| **Required tests** | Performance: API p50/p95/p99 by endpoint class; queue wait; worker throughput; DB pool saturation; model/tool latency; frontend INP/LCP and bundle size. Each result must record environment, workload, concurrency, duration, percentiles, and command. |
| **Evidence required** | A recorded benchmark report meeting the `docs/PERFORMANCE.md` protocol. **No benchmark has been run yet; no budget is met or disproven.** |
| **Milestone** | 9 |
| **Evidence status** | Partial: one local load test of API reads and submission (`docs/PERFORMANCE.md`); queue wait and worker throughput measured once with the mock model; the UI is not measured |

### PR-014 — CLI parity

| Field | Detail |
|---|---|
| **Requirement** | CLI supports core task submission, status, event/progress viewing, cancellation, and approval actions as authorized. |
| **Components** | Rust CLI; shared HTTP client |
| **Authoritative spec** | `ARCHITECTURE.md` § CLI; `docs/API_CONTRACTS.md` |
| **Required tests** | Integration: each core command works against the live API; authorization failures surfaced clearly; CLI performs no direct database access and embeds no lifecycle rules. |
| **Evidence required** | Integration test output; review confirming no duplicated logic |
| **Milestone** | 3 |
| **Evidence status** | Partial: `the_cli_drives_the_api` in `cli/tests/cli.rs` covers submit, list, get, watch, cancel, approve and reject; reviewed on 2026-12-19: no database access, one API call per command except `login`; the one lifecycle rule it holds is that `watch` ends on `completed`, `failed` or `cancelled` |

### PR-015 — Usable UI states

| Field | Detail |
|---|---|
| **Requirement** | Dashboard includes loading, empty, success, error, reconnecting, approval-needed, and cancelled states. |
| **Components** | Dashboard routes/components; SSE client state machine |
| **Authoritative spec** | `Design-system.md` § Components and states |
| **Required tests** | Frontend: each state renders; keyboard navigation and focus; accessible names; reduced-motion respected; responsive layouts; SSE reconnect reconciliation. Automated accessibility checks. |
| **Evidence required** | Component/E2E test output; accessibility check results |
| **Milestone** | 4, extended in 6 |
| **Evidence status** | Partial: Vitest tests in `frontend/lib/` and `frontend/components/` (state labels, stream reconnect, expiry) and browser tests in `frontend/e2e/` (empty, completed, approval, rejected, cancelled, sign-in errors, keyboard shortcuts, focus, 320 px width, phone decision and cancel bars, offline sign-in). Loading states have no browser test; reduced motion is not tested; no automated accessibility checker ran |

---

## Non-functional requirements

### NFR-01 — Submission does not wait for execution

| Field | Detail |
|---|---|
| **Requirement** | Task submission remains fast and never awaits full graph execution. |
| **Authoritative spec** | `ARCHITECTURE.md` § 2 principle 1; `docs/PERFORMANCE.md` |
| **Required tests** | Integration: submission returns while the task is still non-terminal. Performance: submission p95 under the documented budget **with graph execution deliberately slow** (mock adapter with an injected delay). |
| **Evidence required** | Benchmark report including the slow-graph condition |
| **Milestone** | 5, measured in 9 |
| **Evidence status** | Partial: the handler only records the task and dispatch intent (`submission_commits_the_task_with_its_dispatch_intent` in `backend/tests/tasks_api.rs`); not benchmarked with a slow graph |

### NFR-02 — Secret hygiene

| Field | Detail |
|---|---|
| **Requirement** | No secrets in source control, logs, error payloads, or model prompts. |
| **Authoritative spec** | `docs/SECURITY.md`; `docs/decisions/0006-data-retention-and-privacy.md` |
| **Required tests** | Unit: redaction. Integration: error responses never contain internal paths, stack traces, or credentials. Review: `.gitignore` excludes environment files while permitting `.env.example`; a secret scan runs in CI. |
| **Evidence required** | Secret-scan output; redaction test output |
| **Milestone** | 1, continuous |
| **Evidence status** | Partial - a configuration test verifies a rejected database URL is not echoed, and a readiness test verifies no detail is returned; broader secret hygiene is unverified |

### NFR-03 — Bounded resource consumption

| Field | Detail |
|---|---|
| **Requirement** | Execution time, concurrency, retries, output size, and spend are bounded. |
| **Authoritative spec** | `docs/AGENT_RUNTIME.md` § budgets; `docs/decisions/0005-model-provider-strategy.md` |
| **Required tests** | Integration: step/tool/token/time ceilings enforced; runaway loop terminated by the circuit breaker; concurrency limit respected under load. |
| **Evidence required** | Integration + load test output demonstrating each ceiling triggers |
| **Milestone** | 5, extended in 7 |
| **Evidence status** | Partial: plan size (`test_empty_or_oversized_plan_fails` in `agent/tests/test_graph.py`), job threads (`test_serve_runs_jobs_on_several_threads` in `agent/tests/test_worker.py`), body size and stream caps (`open_streams_are_capped_and_a_dropped_one_frees_its_slot` in `backend/tests/tasks_api.rs`); task deadline, submission rate limit and stream lifetime (`a_user_can_submit_only_so_many_tasks_a_minute`, `a_stream_ends_at_the_end_of_its_lifetime`); no token or cost ceiling |

### NFR-04 — Reproducible setup

| Field | Detail |
|---|---|
| **Requirement** | A clean clone can be set up and its checks run reproducibly. |
| **Authoritative spec** | `docs/decisions/0007-runtime-and-package-managers.md`; `PLAN.md` Milestone 1 |
| **Required tests** | CI: clean-clone install from lockfiles succeeds; lint, type-check, and unit tests pass from a clean checkout. |
| **Evidence required** | Recorded CI run; documented setup commands that were actually executed |
| **Milestone** | 1 |
| **Evidence status** | Partial - on 2026-12-18 the Rust tests, Clippy, the PostgreSQL migration test and a Compose smoke test ran locally; CI passed on GitHub on 2026-12-19 at `9ef5f7d` (all four jobs), from a clean checkout with lockfiles |

### NFR-05 — Security controls are tested, not asserted

| Field | Detail |
|---|---|
| **Requirement** | No security control is claimed unless a test demonstrates it. |
| **Authoritative spec** | `docs/SECURITY.md` § review checklist; `docs/THREAT_MODEL.md` § security test plan |
| **Required tests** | The security test plan in `docs/THREAT_MODEL.md` maps each significant threat to a concrete test. |
| **Evidence required** | Completed security checklist with linked test evidence — currently **entirely unchecked** in `docs/SECURITY.md` |
| **Milestone** | Continuous; gate in 9 |
| **Evidence status** | Partial: `docs/THREAT_MODEL.md` § 8.1 maps the threat tests that exist; no checklist item is complete |

---

## Security requirements (SR-01 … SR-25)

`docs/THREAT_MODEL.md` § 7 defines 25 testable security requirements, each derived from one or more of the 46 identified threats. They are reproduced here **only as an index** so that a reviewer can see coverage at a glance; `docs/THREAT_MODEL.md` is authoritative for their text, derivation, and test plan.

Statuses below reflect the full security requirements, not just the foundation slice. **Partial** rows cite the local evidence behind them and what is missing; **Not started** rows have not been assessed as built.

| SR | Summary | Primary threat(s) | Milestone | Status |
|---|---|---|---|---|
| SR-01 | Every non-public endpoint authenticates in one shared dependency; a route without it fails closed | TM-S-01 | 3 | Partial: one extractor for sessions and tokens; `every_task_route_requires_a_session` and `a_bad_bearer_is_refused_everywhere_even_beside_a_session` in `backend/tests/tasks_api.rs` |
| SR-02 | Per-task authorization on every read/stream/cancel/approve/result; `task_id` never confers authorization | TM-S-02, TM-I-01 | 3 | Partial: `another_workspace_looks_like_no_task_at_all`, `only_a_member_may_stream_and_a_read_token_may`, `cancel_and_approval_respect_workspace_and_role` and `a_result_is_hidden_from_everyone_who_cannot_read_the_task` in `backend/tests/tasks_api.rs` |
| SR-03 | Cross-tenant isolation enforced at query time, never as a post-retrieval filter | TM-I-01, TM-AI-12 | 3 | Partial: queries are scoped by workspace membership; the tests listed for SR-02 |
| SR-04 | Transitions validated centrally; only the domain function writes task state | TM-T-01 | 2 | Partial: `backend/tests/task.rs` checks the transition table and the worker's edges against it; the worker writes state itself |
| SR-05 | Tool/MCP execution deny-by-default and allowlisted per task and stage | TM-E-02 | 7 | Partial: fixed sandbox tools, file search and operator-listed MCP tools, anything else denied and recorded (`test_anything_else_is_denied`, `test_an_unlisted_mcp_tool_is_denied`, `test_a_denied_call_is_reported_back_and_recorded`); not scoped per task or stage |
| SR-06 | **Authorization derives solely from server-side policy; never from model, tool, MCP, retrieved, or repository content** | TM-E-01, TM-AI-06 | 3, 7 | Partial: the gateway alone decides (`test_output_claiming_approval_approves_nothing`, `test_a_plan_cannot_grant_itself_anything`, `test_a_planted_file_cannot_get_more_than_the_rules_allow`); no test covers every untrusted channel |
| SR-07 | Tool arguments schema-validated, with path scope enforced after normalization | TM-E-05 | 7 | Partial: each tool's arguments are checked, and paths again after symlink resolution (`agent/tests/test_tools.py`, `test_a_symlink_cannot_leave_the_workspace`); an MCP tool's own arguments are only bounded as JSON, not checked against its schema |
| SR-08 | Timeout, output-size, and argument-size bounds on every tool call; fail rather than truncate silently | TM-D-04, TM-E-02 | 7 | Partial: time, memory, disk and output limits (`test_a_script_past_the_time_limit_is_stopped`, `test_output_is_cut_at_the_limit`, `test_a_hanging_server_is_stopped`); cut output is marked and reported as a failure |
| SR-09 | Security-relevant decisions audited append-only with actor/task/attempt/stage/outcome/correlation | TM-T-06, TM-R-03 | 5 | Partial: submission, decisions and tool calls write audit rows (`test_a_tool_call_is_approved_audited_and_cleaned_up`, `test_a_call_whose_reply_was_lost_is_still_recorded`); rows do not carry the stage, and the database does not stop updates or deletes (SR-22) |
| SR-10 | Shell and repo-modifying operations sandboxed; egress denied by default except allowlist | TM-E-03, TM-AI-07, TM-AI-08 | 7 | Partial: files and Python run in a container with no network or credentials (`test_the_container_is_locked_down`, `test_the_sandbox_has_no_network_and_no_privileges`); there is no shell or repository tool |
| SR-11 | Consequential operations require a durable, single-use, scope-bound approval re-checked on resume | TM-E-06, TM-AI-14 | 6, 7 | Partial: one decision per gate, bound to the task and re-checked on resume (`approval_resumes_once_and_cannot_be_changed`, `only_the_live_gate_of_this_task_can_be_decided`, `test_a_run_executes_the_approved_bytes`) |
| SR-12 | Wall-clock deadlines, iteration bounds, retry budgets, tool-call ceilings enforced | TM-D-02, TM-D-05, TM-AI-09 | 5 | Partial: task deadline, job attempt limit, plan size, 5 tool calls a step and 40 a task (`test_a_sixth_call_in_a_step_ends_the_task`, `test_a_forty_first_call_in_a_task_ends_it`) |
| SR-13 | Per-task and per-tenant token/cost ceilings enforced before provider and tool calls | TM-AI-10 | 5 | Partial: a token budget per task (`test_the_token_budget_stops_further_model_calls`); no per-workspace ceiling, and no cost because only local models are enabled |
| SR-14 | Model/tool/MCP/retrieved/repository content treated as untrusted data, never in the instruction position | TM-AI-02, TM-AI-03, TM-AI-04 | 5, 7 | Partial: tool, search and MCP results are wrapped as data (`test_a_result_cannot_close_its_own_delimiter`, `test_a_search_runs_without_approval_and_its_result_is_data`) and MCP descriptions come from the operator; model behaviour under injection is not evaluated |
| SR-15 | Secrets absent from tracked files, logs, and error envelopes; redacted at the logging boundary | TM-I-02 | 1 | Partial — configuration tests verify malformed/missing settings do not expose supplied credentials; broader tracked-file, logging, and redaction coverage remains unverified |
| SR-16 | Idempotent job handling; duplicate delivery yields exactly one recorded effect | TM-T-03 | 5 | Partial: claim, lease and replay tests in `agent/tests/test_worker.py`; a tool call interrupted by a crash can run again |
| SR-17 | Cancellation acceptance represented distinctly from worker-acknowledged `cancelled` | TM-R-02 | 6 | Partial: `cancelling_a_running_task_only_records_the_request` in `backend/tests/tasks_api.rs` |
| SR-18 | Request size/content-type/shape validated; submission, cancel, approve rate-limited | TM-D-01 | 3 | Partial: 64 KiB body limit (1 MiB for file upload) and unknown fields refused; submissions are limited per user and password checks run at most 4 at once; cancel and approval are not limited |
| SR-19 | Checkpoints integrity-protected, deserialized via safe typed schemas, policy re-validated on resume | TM-T-02, TM-AI-11 | 5 | Partial: strict deserialization (`test_stored_objects_of_unknown_types_are_not_rebuilt`) and approvals re-read from their own table; checkpoints have no integrity protection |
| SR-20 | Verification derived only from executed checks; "not run" distinguished from "passed"; runs in sandbox | TM-T-05, TM-AI-07 | 5, 7 | Partial: only the submitter's check verifies, run in the sandbox, and `not_run` is shown as not checked (`agent/tests/test_tool_graph.py`, `test_runner.py`, `test_worker.py`); tasks completed before 2026-12-21 keep the model's verdict, and check adequacy is not judged |
| SR-21 | Health/readiness endpoints leak no version, host, connection, or configuration detail | TM-I-06 | 3, 4 | Partial - generic `/healthz` and `/readyz` responses have unit and live outage evidence; full security requirement remains open |
| SR-22 | Least-privilege DB roles per component; no application role can modify or delete audit records | TM-I-05, TM-T-06 | 2 | Partial: limited roles for the API and the worker (migration `0017`, `backend/tests/roles.rs`; the API and worker tests run under them); neither can change the schema, but `prune`, `erase` and `migrate` use the owner account |
| SR-23 | Retention/deletion defined per artifact class with a working deletion path | TM-I-03 | 1, 9 | Partial: manual `devflow-api prune` (`backend/tests/retention.rs`), `devflow-api erase` (`backend/tests/erasure.rs`) and encrypted backups on demand; old backups and logs are not removed |
| SR-24 | Sandbox egress and hosted-provider use governed by explicit documented policy | TM-AI-07, TM-AI-08 | 7 | Partial: hosted providers stay disabled (ADR 0005); the sandbox has no network (ADR 0009); not reviewed against this requirement |
| SR-25 | Approval surfaces distinguish platform vs model content; state action, scope, and effect; deduplicate | TM-AI-13, TM-AI-14 | 6 | Partial: the gate shows the action, scope and exact content apart from the agent's words (`frontend/e2e/approval.spec.ts`, `test_a_write_waits_with_the_whole_content_shown`); repeated identical requests are not deduplicated |

**Note on SR-23 and SR-24:** their governing decisions (ADRs 0005, 0006 and 0009) are **Accepted**. SR-23 does not cover backups or logs.

---

## Coverage summary

As reviewed on 2026-12-21. `Partial` means some evidence exists, not that the requirement is accepted.

| Category | Count | Met | Partial | Not started |
|---|---:|---:|---:|---:|
| Functional requirements (PR-xxx) | 15 | 0 | 15 | 0 |
| Non-functional requirements (NFR-xx) | 5 | 0 | 5 | 0 |
| Security requirements (SR-xx, `docs/THREAT_MODEL.md`) | 25 | 0 | 25 | 0 |

No security checklist item in `docs/SECURITY.md` is ticked.

---

## Maintenance rules

1. **Update this table in the same change set** that implements or tests a requirement.
2. **Never mark a row `Met` without linked evidence** — a command output, a test report, or a recorded benchmark. A design document alone is not evidence.
3. When a requirement changes, update `PRD.md` first, then this table — not the reverse.
4. When a new requirement is added, add its row before implementing it.
5. If a requirement is dropped or deferred, record that decision in `docs/decisions/` rather than deleting the row.

## Related documents

- [`../PRD.md`](../PRD.md) — authoritative requirement text and acceptance criteria
- [`../SPEC.md`](../SPEC.md) — lifecycle and contract semantics
- [`../ARCHITECTURE.md`](../ARCHITECTURE.md) — component responsibilities
- [`../PLAN.md`](../PLAN.md) — milestone definitions and exit criteria
- [`TESTING.md`](TESTING.md) — test levels and quality gates
- [`SECURITY.md`](SECURITY.md) — security baseline and checklist
- [`THREAT_MODEL.md`](THREAT_MODEL.md) — threats, mitigations, and security test plan
- [`PERFORMANCE.md`](PERFORMANCE.md) — authoritative performance budgets and protocol
