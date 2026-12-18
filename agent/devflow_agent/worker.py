"""Runs accepted tasks: claims `dispatch` outbox rows, runs the graph, records the outcome.

Writes the same rows as backend/src/decisions.rs. Every task write first locks the task
row, then touches `outbox`: the API's order, so the two never deadlock. The claim touches
`outbox` only, and no transaction is open while the graph runs.

Run with `python -m devflow_agent.worker`; DEVFLOW_DATABASE_URL names the database.
"""

import json
import logging
import os
import signal
import socket
import threading
import uuid
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import psycopg
from psycopg.types.json import Jsonb

from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.graph import MockModel, Step, build_graph

LOGGER = logging.getLogger(__name__)

# Proposed values: none is decided yet.
LEASE_SECONDS = 300.0  # must outlast one graph run, or a second worker reclaims the job
BACKOFF_SECONDS = 30.0
POLL_SECONDS = 2.0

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


@dataclass
class Task:
    id: int
    public_id: uuid.UUID
    state: str
    attempt: int
    attempt_id: int | None
    description: str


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
        "WHERE id = (SELECT id FROM outbox WHERE intent_type = 'dispatch' AND "
        "((status = 'pending' AND next_attempt_at <= now()) "
        "OR (status = 'claimed' AND lease_expires_at <= now())) "
        "ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED) "
        "RETURNING id, task_id, intent_type, attempt_count, max_attempts",
        (worker, lease_seconds),
    ).fetchone()
    return Job(*row) if row else None


def lock_task(conn: psycopg.Connection, task_id: int) -> Task | None:
    """Call inside a transaction; the lock holds until it ends."""
    row = conn.execute(
        "SELECT id, public_id, state, attempt_count, current_attempt_id, description "
        "FROM tasks WHERE id = %s FOR UPDATE",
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
        "payload) VALUES ('worker', 'task.status_changed', 'task', %s, %s, 'success', %s)",
        (task.id, task.id, Jsonb({"from_state": task.state, "to_state": to, "reason": reason})),
    )
    event(conn, task, "task.status_changed", {}, (task.state, to), reason)
    task.state = to
    if to == "completed":
        payload = {"finished_at": finished_at, "result_summary": summary[:200]}
        event(conn, task, "task.completed", {**payload, "verification_status": "passed"})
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
        "started_at = coalesce(started_at, now()) WHERE id = %s",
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


def give_up(conn: psycopg.Connection, job: Job, worker: str, code: str) -> None:
    """Dead-letters the job; a running task fails instead of staying running."""
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        if task is not None and task.state == "running":
            advance(conn, task, "failed", "retries_exhausted")
        conn.execute(
            "UPDATE outbox SET status = 'dead_letter', dead_lettered_at = now(), "
            f"last_error_code = %s {OURS}",
            (code, job.id, worker),
        )


def run_graph(graph: Any, task: Task) -> dict[str, Any]:
    """Continues the task's thread from its last checkpoint, so redelivery is harmless."""
    config = {"configurable": {"thread_id": str(task.public_id)}}
    snapshot = graph.get_state(config)
    if snapshot.next:
        return graph.invoke(None, config)
    if snapshot.values:
        return snapshot.values  # finished, but the outcome was never recorded
    return graph.invoke({"task": task.description}, config)


def dispatch(conn: psycopg.Connection, graph: Any, job: Job, worker: str) -> None:
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        if task is None or task.state not in ("queued", "running"):
            deliver(conn, job, worker)  # cancelled, or otherwise moved on: nothing to do
            return
        if task.state == "queued":
            start(conn, task, worker)
    values = run_graph(graph, task)
    with conn.transaction():
        task = lock_task(conn, job.task_id)
        if task is not None and task.state == "running":
            status, reason = values.get("status"), values.get("terminal_reason")
            if status not in ("completed", "failed"):
                raise RuntimeError(f"unhandled graph outcome {status}")
            advance(conn, task, status, reason, summary=str(values.get("report", "")))
        deliver(conn, job, worker)


def run_once(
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
    LOGGER.info("job %s: %s for task %s, attempt %s", job.id, job.intent, job.task_id, job.attempts)
    if job.attempts > job.max_attempts:
        give_up(conn, job, worker, "lease_expired")  # earlier workers died holding it
        return True
    try:
        dispatch(conn, graph, job, worker)
    except Exception as error:  # noqa: BLE001 - detail may contain secrets: keep the type only.
        code = type(error).__name__
        LOGGER.warning("job %s failed (%s)", job.id, code)
        if job.attempts >= job.max_attempts:
            give_up(conn, job, worker, code)
        else:
            release(conn, job, worker, code, backoff_seconds)
    return True


def run(url: str, stop: threading.Event) -> None:
    """One job at a time until `stop` is set; a database error ends the process."""
    worker = f"{socket.gethostname()}-{os.getpid()}"
    with connect(url) as conn, postgres_checkpointer(url) as saver:
        # Mock model only: ADR 0005 is Proposed.
        graph = build_graph(MockModel([Step("plan the change")]), saver)
        while not stop.is_set():
            if not run_once(conn, graph, worker):
                stop.wait(POLL_SECONDS)


def main() -> None:
    url = os.environ.get("DEVFLOW_DATABASE_URL")
    if not url:
        raise SystemExit("DEVFLOW_DATABASE_URL is required")
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    stop = threading.Event()
    for name in (signal.SIGINT, signal.SIGTERM):
        signal.signal(name, lambda *_: stop.set())  # finish the current job, then stop
    run(url, stop)


if __name__ == "__main__":
    main()
