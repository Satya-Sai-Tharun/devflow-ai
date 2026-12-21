"""Runs accepted tasks: claims outbox rows, runs the graph, records the outcome.

Writes the same rows as backend/src/decisions.rs. Every task write first locks the task
row, then touches `outbox`: the API's order, so the two never deadlock. The claim touches
`outbox` only, and no transaction is open while the graph runs. Overdue approval gates are
expired here (sweep) and nowhere else.

Run with `python -m devflow_agent.worker`; DEVFLOW_DATABASE_URL names the database.
"""

import json
import logging
import os
import signal
import socket
import threading
import time
import uuid
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import psycopg
from langgraph.types import Command
from psycopg import sql
from psycopg.types.json import Jsonb

from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.files import Files
from devflow_agent.graph import ANSWER_CHARS, MockModel, Model, Step, build_graph
from devflow_agent.ollama import OllamaModel
from devflow_agent.tools import RunnerClient, ToolBusy, ToolDown

LOGGER = logging.getLogger(__name__)

# Approved by the owner on 2026-12-21 (ADR 0002).
LEASE_SECONDS = 300.0  # renewed every third of it while a job runs
BACKOFF_SECONDS = 30.0
POLL_SECONDS = 2.0
APPROVAL_HOURS = 24  # accepted default, docs/API_CONTRACTS.md section 6.4
# How long a task may stay `running`, across attempts; an approval wait does not count.
TASK_DEADLINE_SECONDS = 30 * 60.0
# Each job thread holds up to three connections (jobs, checkpoints, lease renewal), so
# four threads use at most 12 per worker process, well under PostgreSQL's default 100.
JOB_THREADS = 4
JOIN_SECONDS = 30.0  # how long shutdown waits for running jobs
DEMO_SCOPE = "demo:no_side_effect"  # the mock model's gated step changes nothing
SANDBOX_CHECK_SECONDS = 60.0
STAGES = {
    "planner": "planning",
    "execute": "executing",
    "tool": "executing",
    "answer": "executing",
    "verify": "verifying",
}

EDGES = {
    (edge["from"], edge["to"], reason)
    for edge in json.loads(Path(__file__).with_name("edges.json").read_text())
    for reason in edge["reasons"]
}
OUTCOMES = {"completed": "succeeded", "failed": "failed", "cancelled": "cancelled"}
TIMESTAMP = "to_char({} AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')"


@dataclass(frozen=True)
class Job:
    id: int
    task_id: int
    intent: str
    attempts: int
    max_attempts: int
    request_id: str | None  # of the submission; client-chosen, for finding records only


@dataclass
class Task:
    id: int
    public_id: uuid.UUID
    state: str
    attempt: int
    attempt_id: int | None
    description: str
    cancel_requested: bool
    check: str | None


class LeaseLost(Exception):
    """Another worker took the job over, or it is gone: this worker must write nothing."""


def connect(url: str) -> psycopg.Connection:
    """Autocommit, so nothing stays open between `conn.transaction()` blocks."""
    conn = psycopg.connect(url, autocommit=True, connect_timeout=10)
    conn.execute("SET lock_timeout = '5s'")
    conn.execute("SET statement_timeout = '30s'")
    return conn


def claim(conn: psycopg.Connection, worker: str, lease_seconds: float) -> Job | None:
    """Lease one due row: pending, or claimed by a worker whose lease ran out."""
    row = conn.execute(
        "UPDATE outbox SET status = 'claimed', attempt_count = attempt_count + 1, "
        "claimed_at = now(), lease_owner = %s, lease_expires_at = now() + make_interval(secs => %s) "
        "WHERE id = (SELECT id FROM outbox WHERE "
        "((status = 'pending' AND next_attempt_at <= now()) "
        "OR (status = 'claimed' AND lease_expires_at <= now())) "
        "ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) "
        "RETURNING id, task_id, intent_type, attempt_count, max_attempts, "
        "(SELECT correlation_id FROM tasks WHERE id = outbox.task_id)",
        (worker, lease_seconds),
    ).fetchone()
    return Job(*row) if row else None


def lock_task(conn: psycopg.Connection, task_id: int) -> Task | None:
    """Call inside a transaction; the lock holds until it ends."""
    row = conn.execute(
        "SELECT id, public_id, state, attempt_count, current_attempt_id, description, "
        "cancel_requested_at IS NOT NULL, check_script FROM tasks WHERE id = %s FOR UPDATE",
        (task_id,),
    ).fetchone()
    return Task(*row) if row else None


def event(
    conn: psycopg.Connection,
    task: Task,
    kind: str,
    payload: dict[str, Any],
    change: tuple[str, str] | None = None,
    reason: str | None = None,
) -> None:
    """Appends to the locked task's log; `seq` is safe only under the task lock."""
    conn.execute(
        "INSERT INTO task_events (task_id, seq, event_type, actor, from_state, to_state, "
        "reason, attempt, payload) "
        "SELECT %s, coalesce(max(seq), 0) + 1, %s, 'worker', %s, %s, %s, %s, %s "
        "FROM task_events WHERE task_id = %s",
        (
            task.id,
            kind,
            change and change[0],
            change and change[1],
            reason,
            task.attempt,
            Jsonb(payload),
            task.id,
        ),
    )


def advance(
    conn: psycopg.Connection, task: Task, to: str, reason: str | None = None, summary: str = ""
) -> None:
    """Moves the locked task along an edge in edges.json and records it.

    A terminal state also ends the attempt and writes its terminal event last.
    """
    if (task.state, to, reason) not in EDGES:
        raise ValueError(f"illegal transition {task.state} -> {to} ({reason})")
    terminal = to in OUTCOMES
    row = conn.execute(
        "UPDATE tasks SET state = %s, terminal_reason = %s, "
        "finished_at = CASE WHEN %s THEN now() END, state_changed_at = now(), "
        "updated_at = now(), version = version + 1 WHERE id = %s "
        f"RETURNING {TIMESTAMP.format('finished_at')}",
        (to, reason, terminal, task.id),
    ).fetchone()
    finished_at = row[0] if row else None
    if terminal:
        conn.execute(
            "UPDATE task_attempts SET ended_at = now(), outcome = %s, error_code = %s WHERE id = %s",
            (OUTCOMES[to], reason if to == "failed" else None, task.attempt_id),
        )
    conn.execute(
        "INSERT INTO task_transitions (task_id, attempt_id, from_state, to_state, actor_type, reason) "
        "VALUES (%s, %s, %s, %s, 'worker', %s)",
        (task.id, task.attempt_id, task.state, to, reason),
    )
    conn.execute(
        "INSERT INTO audit_events (actor_type, action, target_type, target_id, task_id, outcome, "
        "payload, correlation_id) VALUES ('worker', 'task.status_changed', 'task', %s, %s, "
        "'success', %s, (SELECT correlation_id FROM tasks WHERE id = %s))",
        (
            task.id,
            task.id,
            Jsonb({"from_state": task.state, "to_state": to, "reason": reason}),
            task.id,
        ),
    )
    event(conn, task, "task.status_changed", {}, (task.state, to), reason)
    task.state = to
    if to == "completed":
        payload = {"finished_at": finished_at, "result_summary": summary[:200]}
        payload["truncated"] = len(summary) > 200
        verdict = "passed" if reason == "completed_verified" else "not_run"
        event(conn, task, "task.completed", {**payload, "verification_status": verdict})
    elif to == "failed":
        payload = {"finished_at": finished_at, "code": reason, "attempt": task.attempt}
        message = f"The task failed: {reason}."
        event(conn, task, "task.failed", {**payload, "message": message}, reason=reason)
    elif to == "cancelled":
        payload = {"confirmed_at": finished_at, "actor": "worker"}
        event(conn, task, "task.cancelled", payload, reason=reason)


def start(conn: psycopg.Connection, task: Task, worker: str) -> None:
    """Opens the task's next attempt and moves it from queued to running."""
    row = conn.execute(
        "INSERT INTO task_attempts (task_id, attempt_number, worker_id) VALUES (%s, %s, %s) "
        "RETURNING id",
        (task.id, task.attempt + 1, worker),
    ).fetchone()
    assert row is not None
    conn.execute(
        "UPDATE tasks SET attempt_count = attempt_count + 1, current_attempt_id = %s, "
        "started_at = coalesce(started_at, now()), stage = NULL WHERE id = %s",
        (row[0], task.id),
    )
    task.attempt, task.attempt_id = task.attempt + 1, row[0]
    advance(conn, task, "running")


# The outbox updates below match only our own live lease: a row the API deleted, or that
# another worker reclaimed, is left as it is.
OURS = "WHERE id = %s AND lease_owner = %s AND status = 'claimed'"


def deliver(conn: psycopg.Connection, job: Job, worker: str) -> None:
    conn.execute(
        f"UPDATE outbox SET status = 'delivered', delivered_at = now() {OURS}", (job.id, worker)
    )


def release(conn: psycopg.Connection, job: Job, worker: str, code: str, backoff: float) -> None:
    conn.execute(
        "UPDATE outbox SET status = 'pending', next_attempt_at = now() + make_interval(secs => %s), "
        f"lease_owner = NULL, lease_expires_at = NULL, last_error_code = %s {OURS}",
        (backoff, code, job.id, worker),
    )


def busy(conn: psycopg.Connection, job: Job) -> bool:
    """Whether another job of the task holds a live lease. Call under the task lock."""
    row = conn.execute(
        "SELECT 1 FROM outbox WHERE task_id = %s AND id <> %s AND status = 'claimed' "
        "AND lease_expires_at > now()",
        (job.task_id, job.id),
    ).fetchone()
    return row is not None


def defer(conn: psycopg.Connection, job: Job, worker: str) -> None:
    """Hands the job back for later without counting this claim towards dead-lettering."""
    conn.execute(
        "UPDATE outbox SET status = 'pending', attempt_count = attempt_count - 1, "
        "next_attempt_at = now() + make_interval(secs => %s), lease_owner = NULL, "
        f"lease_expires_at = NULL {OURS}",
        (BACKOFF_SECONDS, job.id, worker),
    )


def give_up(conn: psycopg.Connection, job: Job, worker: str, code: str) -> None:
    """Dead-letters the job; a queued or running task fails instead of staying put."""
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        ours = conn.execute(
            "UPDATE outbox SET status = 'dead_letter', dead_lettered_at = now(), "
            f"last_error_code = %s {OURS} RETURNING id",
            (code, job.id, worker),
        ).fetchone()
        if ours and task is not None and task.state in ("queued", "running"):
            advance(conn, task, "failed", "retries_exhausted")


def heartbeat(conn: psycopg.Connection, job: Job, worker: str, lease_seconds: float) -> bool:
    """Extends the lease; False once the task should stop. Raises LeaseLost."""
    row = conn.execute(
        f"UPDATE outbox SET lease_expires_at = now() + make_interval(secs => %s) {OURS} "
        "RETURNING (SELECT state = 'running' AND cancel_requested_at IS NULL "
        "AND state_changed_at > now() - make_interval(secs => %s) "
        "FROM tasks WHERE id = outbox.task_id)",
        (lease_seconds, job.id, worker, TASK_DEADLINE_SECONDS),
    ).fetchone()
    if row is None:
        raise LeaseLost
    return bool(row[0])


def keep_leased(
    url: str,
    job: Job,
    worker: str,
    lease_seconds: float,
    done: threading.Event,
    lost: threading.Event,
) -> None:
    """Renews the lease on its own connection until `done`, so one long step keeps it.

    Sets `lost` if the lease or the connection is lost; the job then writes nothing more.
    """
    try:
        with connect(url) as beat:
            while not done.wait(lease_seconds / 3):
                heartbeat(beat, job, worker, lease_seconds)
    except Exception as error:  # noqa: BLE001 - detail may contain secrets: keep the type only.
        LOGGER.warning("job %s: lease renewal stopped (%s)", job.id, type(error).__name__)
        lost.set()


def pause(conn: psycopg.Connection, task: Task, gate: dict[str, Any]) -> None:
    """Opens the gate the graph waits at, under the graph's own approval ID."""
    approval_id = uuid.UUID(gate["approval_id"])
    row = conn.execute(
        "INSERT INTO approvals (task_id, attempt_id, public_id, requested_action, "
        "requested_scope, detail, requested_by_type, expires_at) "
        "VALUES (%s, %s, %s, %s, %s, %s, 'worker', now() + make_interval(hours => %s)) "
        f"RETURNING {TIMESTAMP.format('requested_at')}, {TIMESTAMP.format('expires_at')}",
        (
            task.id,
            task.attempt_id,
            approval_id,
            gate["action"],
            Jsonb(gate.get("scope", DEMO_SCOPE)),
            gate.get("detail"),
            APPROVAL_HOURS,
        ),
    ).fetchone()
    assert row is not None
    advance(conn, task, "needs_approval")
    payload = {
        "approval_id": "appr_" + approval_id.hex,
        "scope": gate.get("scope", DEMO_SCOPE),
        "requested_at": row[0],
        "expires_at": row[1],
        "summary": gate["action"][:200],
    }
    event(conn, task, "approval.requested", payload)


def overdue(conn: psycopg.Connection, task_id: int) -> bool:
    row = conn.execute(
        "SELECT 1 FROM tasks WHERE id = %s AND state = 'running' "
        "AND state_changed_at <= now() - make_interval(secs => %s)",
        (task_id, TASK_DEADLINE_SECONDS),
    ).fetchone()
    return row is not None


def expire_running(conn: psycopg.Connection) -> int:
    """Fails tasks past their deadline, including one whose worker hangs inside a step."""
    rows = conn.execute(
        "SELECT id FROM tasks WHERE state = 'running' "
        "AND state_changed_at <= now() - make_interval(secs => %s) LIMIT 100",
        (TASK_DEADLINE_SECONDS,),
    ).fetchall()
    failed = 0
    for (task_id,) in rows:
        with conn.transaction():
            task = lock_task(conn, task_id)
            if task is not None and overdue(conn, task_id):
                # ponytail: a hung step still holds its job thread until it returns.
                advance(conn, task, "failed", "budget_exhausted")
                failed += 1
    return failed


def drop_checkpoints(conn: psycopg.Connection) -> None:
    """A finished task needs no checkpoint, and its checkpoints hold model text (ADR 0006).

    Only unfinished and just-finished threads are in the table, so it stays small.
    """
    threads = [
        row[0]
        for row in conn.execute(
            # No task row means the task was erased while a node was still saving.
            "SELECT DISTINCT c.thread_id FROM (SELECT thread_id FROM checkpoints "
            "UNION SELECT thread_id FROM checkpoint_writes) c "
            "LEFT JOIN tasks t ON t.public_id::text = c.thread_id "
            "WHERE t.id IS NULL OR t.finished_at IS NOT NULL LIMIT 100"
        ).fetchall()
    ]
    if not threads:
        return
    with conn.transaction():
        for table in ("checkpoint_writes", "checkpoint_blobs", "checkpoints"):
            query = sql.SQL("DELETE FROM {} WHERE thread_id = ANY(%s)").format(
                sql.Identifier(table)
            )
            conn.execute(query, (threads,))


def record_calls(conn: psycopg.Connection, task: Task, update: Any) -> None:
    """Usage per task and attempt (ADR 0005): counts and timing, no text."""
    for call in update.get("calls", []) if isinstance(update, dict) else []:
        conn.execute(
            "INSERT INTO model_calls (task_id, attempt_id, kind, provider, model, "
            "input_tokens, output_tokens, duration_ms, outcome) "
            "VALUES (%(task)s, %(attempt)s, %(kind)s, %(provider)s, %(model)s, "
            "%(input_tokens)s, %(output_tokens)s, %(duration_ms)s, %(outcome)s)",
            {**call, "task": task.id, "attempt": task.attempt_id},
        )


def record_invocations(conn: psycopg.Connection, task: Task, update: Any) -> None:
    """One audit row per tool call (ADR 0009): which tool and a digest, never the arguments."""
    for call in update.get("invocations", []) if isinstance(update, dict) else []:
        payload = {"tool": call["tool"], "args_digest": call["digest"], "duration_ms": call["ms"]}
        conn.execute(
            "INSERT INTO audit_events (actor_type, action, target_type, target_id, task_id, "
            "outcome, payload, correlation_id) VALUES ('tool', 'tool.invoked', 'task', %s, %s, "
            "%s, %s, (SELECT correlation_id FROM tasks WHERE id = %s))",
            (task.id, task.id, call["outcome"], Jsonb(payload), task.id),
        )


def remove_sandboxes(conn: psycopg.Connection, tools: RunnerClient) -> None:
    """Removes the sandbox of every task that has finished or was erased. Any other with no
    task here stays until the runner's own lifetime ends it: it may be another database's."""
    # Older than a sandbox can live, so there is nothing left to remove.
    conn.execute("DELETE FROM erased_sandboxes WHERE erased_at < now() - interval '2 days'")
    live = tools.sandboxes()
    if not live:
        return
    ids = [uuid.UUID(task) for task in live]
    done = conn.execute(
        "SELECT public_id FROM tasks WHERE public_id = ANY(%(ids)s) AND finished_at IS NOT NULL "
        "UNION SELECT public_id FROM erased_sandboxes WHERE public_id = ANY(%(ids)s)",
        {"ids": ids},
    ).fetchall()
    for (public_id,) in done:
        tools.remove(public_id.hex)
        conn.execute("DELETE FROM erased_sandboxes WHERE public_id = %s", (public_id,))


def sweep(conn: psycopg.Connection) -> int:
    """Fails tasks whose gate expired undecided: the only place expiry is judged.

    Also drops the checkpoints of finished tasks.
    """
    drop_checkpoints(conn)
    gates = conn.execute(
        "SELECT a.task_id FROM approvals a JOIN tasks t ON t.id = a.task_id "
        "WHERE t.state = 'needs_approval' AND a.decision IS NULL AND a.expired_at IS NULL "
        "AND a.expires_at <= now() ORDER BY a.expires_at LIMIT 100"
    ).fetchall()
    expired = expire_running(conn)
    for (task_id,) in gates:
        with conn.transaction():
            task = lock_task(conn, task_id)
            if task is None or task.state != "needs_approval":
                continue  # decided or cancelled meanwhile
            row = conn.execute(
                "UPDATE approvals SET expired_at = now() WHERE task_id = %s AND decision IS NULL "
                "AND expired_at IS NULL AND expires_at <= now() "
                f"RETURNING public_id, requested_scope, {TIMESTAMP.format('expired_at')}",
                (task_id,),
            ).fetchone()
            if row is None:
                continue
            payload = {"approval_id": "appr_" + row[0].hex, "expired_at": row[2], "scope": row[1]}
            event(conn, task, "approval.expired", payload)
            advance(conn, task, "failed", "approval_expired")
            expired += 1
    return expired


def approved(conn: psycopg.Connection, task: Task, gate: dict[str, Any]) -> Command | None:
    """The API's recorded approval of this gate, if any; its timing is not re-judged."""
    row = conn.execute(
        "SELECT decided_by FROM approvals WHERE task_id = %s AND public_id = %s "
        "AND decision = 'approved'",
        (task.id, uuid.UUID(gate["approval_id"])),
    ).fetchone()
    if row is None:
        return None
    answer = {"approval_id": gate["approval_id"], "decision": "approved", "decided_by": str(row[0])}
    return Command(resume=answer)


def show_stage(conn: psycopg.Connection, task: Task, stage: str) -> None:
    """Stores the stage for progress display: no event, no version change."""
    conn.execute(
        "UPDATE tasks SET stage = %s WHERE id = %s AND state = 'running'", (stage, task.id)
    )


def run_graph(
    conn: psycopg.Connection, graph: Any, task: Task, live: Any, config: dict[str, Any]
) -> None:
    """Continues the task's thread from its last checkpoint, so redelivery is harmless.

    Stops between nodes once `live()` is False; the caller reads the outcome from the thread.
    """
    snapshot = graph.get_state(config)
    if snapshot.next == ("approval",):
        start: Any = approved(conn, task, snapshot.values["approval"])
        if start is None:
            return  # still waiting for a decision
    elif snapshot.next or snapshot.tasks:
        # `next` is empty but `tasks` is not when a worker died between saving a node's writes
        # and saving the checkpoint that follows them: resuming applies the writes.
        start = None
    elif snapshot.values:
        return  # finished, but the outcome was never recorded
    else:
        start = {"task": task.description, "sandbox": task.public_id.hex}
        if task.check:
            start["check"] = task.check
    if not live():
        return
    # A "tasks" item with `input` is a node about to run; "updates" is one that has finished.
    for mode, chunk in graph.stream(start, config, stream_mode=["updates", "tasks"]):
        if mode == "updates":
            for update in chunk.values():
                record_calls(conn, task, update)
                record_invocations(conn, task, update)
            if not live():
                return
        elif "input" in chunk and chunk["name"] in STAGES:
            show_stage(conn, task, STAGES[chunk["name"]])


def dispatch(
    url: str, conn: psycopg.Connection, graph: Any, job: Job, worker: str, lease: float
) -> None:
    """Handles every intent: `dispatch` starts the task, `resume` continues it after an
    approval, `cancel` only records the outcome."""
    expected = ("queued", "running") if job.intent == "dispatch" else ("running",)
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        if task is None or task.state not in expected:
            deliver(conn, job, worker)  # cancelled, or otherwise moved on: nothing to do
            return
        if task.state == "queued":
            start(conn, task, worker)
    config = {"configurable": {"thread_id": str(task.public_id)}}
    if job.intent != "cancel":
        done, lost = threading.Event(), threading.Event()

        def live() -> bool:
            if lost.is_set():
                raise LeaseLost
            return heartbeat(conn, job, worker, lease)

        beat = threading.Thread(target=keep_leased, args=(url, job, worker, lease, done, lost))
        beat.start()
        try:
            run_graph(conn, graph, task, live, config)
        finally:
            done.set()
            beat.join(timeout=15)  # connect_timeout (10 s) plus one statement, at most
        if lost.is_set():
            raise LeaseLost
    snapshot = graph.get_state(config)
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        if job.intent == "cancel" and busy(conn, job):
            # Another job still runs the task: it sees the request and confirms the cancel.
            defer(conn, job, worker)
            return
        if task is not None and task.state == "running":
            values = snapshot.values
            if task.cancel_requested:
                advance(conn, task, "cancelled", "cancelled_by_request")
            elif (snapshot.next or values.get("status") not in ("completed", "failed")) and overdue(
                conn, task.id
            ):
                advance(conn, task, "failed", "budget_exhausted")
            elif snapshot.next == ("approval",):
                pause(conn, task, values["approval"])
            elif snapshot.next or values.get("status") not in ("completed", "failed"):
                raise RuntimeError("unhandled graph outcome")
            else:
                summary = str(values.get("report", ""))
                answer = str(values.get("answer", ""))
                if values["status"] == "completed" and answer:
                    conn.execute(
                        "UPDATE tasks SET answer = %s, answer_truncated = %s WHERE id = %s",
                        (answer[:ANSWER_CHARS], len(answer) > ANSWER_CHARS, task.id),
                    )
                if "check_output" in values:
                    conn.execute(
                        "UPDATE tasks SET check_output = %s WHERE id = %s",
                        (values["check_output"], task.id),
                    )
                advance(conn, task, values["status"], values.get("terminal_reason"), summary)
        deliver(conn, job, worker)
    if task is not None:
        LOGGER.info(
            "job %s: task_%s is %s, attempt %s, request %s",
            job.id,
            task.public_id.hex,
            task.state,
            task.attempt,
            job.request_id,
        )


def run_once(
    url: str,
    conn: psycopg.Connection,
    graph: Any,
    worker: str,
    *,
    lease_seconds: float = LEASE_SECONDS,
    backoff_seconds: float = BACKOFF_SECONDS,
) -> bool:
    """Handles at most one job; False when none was due."""
    job = claim(conn, worker, lease_seconds)
    if job is None:
        return False
    LOGGER.info(
        "job %s: %s for task %s, attempt %s, request %s",
        job.id,
        job.intent,
        job.task_id,
        job.attempts,
        job.request_id,
    )
    if job.attempts > job.max_attempts:
        give_up(conn, job, worker, "lease_expired")  # earlier workers died holding it
        return True
    try:
        dispatch(url, conn, graph, job, worker, lease_seconds)
    except ToolBusy:
        LOGGER.info("job %s: the runner is full, trying later", job.id)
        defer(conn, job, worker)  # the task's deadline still bounds the wait
    except LeaseLost:
        LOGGER.warning("job %s: lease lost, leaving it to its new owner", job.id)
    except Exception as error:  # noqa: BLE001 - detail may contain secrets: keep the type only.
        code = type(error).__name__
        LOGGER.warning("job %s failed (%s)", job.id, code)
        if job.attempts >= job.max_attempts:
            give_up(conn, job, worker, code)
        else:
            release(conn, job, worker, code, backoff_seconds)
    return True


def runner_from_env(env: Mapping[str, str]) -> RunnerClient | None:
    """The sandbox runner, if one is configured; without it the worker offers no tools."""
    url = env.get("DEVFLOW_RUNNER_URL")
    return RunnerClient(url, env.get("DEVFLOW_RUNNER_TOKEN", "")) if url else None


def model_from_env(env: Mapping[str, str]) -> Callable[[], Model]:
    """The configured model, as a factory: each job thread gets its own. Errors carry no value."""
    provider = env.get("DEVFLOW_MODEL_PROVIDER") or "mock"
    if provider == "mock":
        return lambda: MockModel([Step("plan the change")])
    if provider != "ollama":
        raise ValueError("DEVFLOW_MODEL_PROVIDER must be mock or ollama")
    name = env.get("DEVFLOW_OLLAMA_MODEL")
    if not name:
        raise ValueError("DEVFLOW_OLLAMA_MODEL is required with the ollama provider")
    url = env.get("DEVFLOW_OLLAMA_URL") or "http://127.0.0.1:11434"
    OllamaModel(url, name)  # refuses a URL off this machine now, not at the first task
    tools = bool(env.get("DEVFLOW_RUNNER_URL"))
    return lambda: OllamaModel(url, name, tools=tools)


def run(url: str, stop: threading.Event) -> None:
    """One job at a time on this thread until `stop` is set; a database error other than a missing
    table ends the process."""
    # The suffix keeps leases apart when replicas share a hostname and PID.
    worker = f"{socket.gethostname()}-{os.getpid()}-{uuid.uuid4().hex[:8]}"
    with connect(url) as conn, postgres_checkpointer(url) as saver:
        tools = runner_from_env(os.environ)
        model = model_from_env(os.environ)()
        if tools is not None and isinstance(model, OllamaModel):
            model.catalogue = tools.catalogue
        graph = build_graph(model, saver, tools=tools, files=Files(url))
        checked = 0.0
        conn.execute("LISTEN outbox")  # migration 0008 notifies on every new job
        while not stop.is_set():
            try:
                if sweep(conn):
                    LOGGER.info("failed overdue tasks or approvals")
                if tools is not None and time.monotonic() - checked >= SANDBOX_CHECK_SECONDS:
                    checked = time.monotonic()
                    try:
                        remove_sandboxes(conn, tools)
                    except ToolDown:
                        LOGGER.warning("the sandbox runner did not answer")
                if not run_once(url, conn, graph, worker):
                    # Returns at the first new job. The timeout still picks up retries that
                    # fall due, expired leases, and a notification missed while busy.
                    # ponytail: every idle thread wakes; one claims, the rest find nothing.
                    list(conn.notifies(timeout=POLL_SECONDS, stop_after=1))
            except psycopg.errors.UndefinedTable:
                # Started before `devflow-api migrate`: wait for it rather than exit.
                LOGGER.warning("the database is not migrated yet; waiting")
                stop.wait(POLL_SECONDS)


def serve(
    url: str, stop: threading.Event, threads: int = JOB_THREADS, join_seconds: float = JOIN_SECONDS
) -> bool:
    """Runs `run` on `threads` threads until `stop`; False if one of them failed.

    One failure stops them all. Waits at most `join_seconds` for running jobs: a thread
    still busy after that is abandoned, and its lease runs out for another worker.
    """
    failed: list[str] = []

    def job() -> None:
        try:
            run(url, stop)
        except Exception as error:  # noqa: BLE001 - detail may contain secrets: keep the type only.
            LOGGER.error("job thread stopped (%s)", type(error).__name__)
            failed.append(type(error).__name__)
        finally:
            stop.set()

    pool = [threading.Thread(target=job, daemon=True) for _ in range(threads)]
    for thread in pool:
        thread.start()
    while not stop.wait(POLL_SECONDS):  # timed, so Ctrl+C reaches the handler on Windows
        pass
    deadline = time.monotonic() + join_seconds
    for thread in pool:
        thread.join(max(0.0, deadline - time.monotonic()))
    return not failed


def main() -> None:
    url = os.environ.get("DEVFLOW_DATABASE_URL")
    if not url:
        raise SystemExit("DEVFLOW_DATABASE_URL is required")
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    global TASK_DEADLINE_SECONDS
    seconds = os.environ.get("DEVFLOW_TASK_DEADLINE_SECONDS", str(int(TASK_DEADLINE_SECONDS)))
    if not seconds.isdigit() or int(seconds) == 0:
        raise SystemExit("DEVFLOW_TASK_DEADLINE_SECONDS must be a positive number of seconds")
    TASK_DEADLINE_SECONDS = float(seconds)
    try:
        model_from_env(os.environ)
        runner_from_env(os.environ)
    except ValueError as error:
        raise SystemExit(str(error)) from None
    stop = threading.Event()
    for name in (signal.SIGINT, signal.SIGTERM):
        signal.signal(name, lambda *_: stop.set())  # finish the current jobs, then stop
    if not serve(url, stop):
        raise SystemExit(1)


if __name__ == "__main__":
    main()
