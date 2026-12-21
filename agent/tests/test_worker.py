"""The worker against PostgreSQL: each test gets a fresh schema with every migration applied."""

import socket
import subprocess
import sys
import threading
import time
import uuid
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import Any

import psycopg
import pytest
from psycopg import sql
from psycopg.conninfo import conninfo_to_dict, make_conninfo

from devflow_agent import worker
from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.graph import Call, MockModel, Step, build_graph
from devflow_agent.ollama import OllamaModel
from devflow_agent.tools import ToolBusy, ToolCall
from devflow_agent.worker import (
    claim,
    connect,
    lock_task,
    model_from_env,
    runner_from_env,
    start,
)
from tests.test_postgres import URL, needs_database


def limited(url: str) -> str:
    """The URL as the worker has it: connected as its limited database role (issue #7)."""
    options = conninfo_to_dict(url).get("options", "")
    return make_conninfo(url, options=f"{options} -c role=devflow_worker")


def as_worker(function: Callable[..., Any]) -> Callable[..., Any]:
    """Runs a worker entry point with every connection it is given or opens limited."""

    def call(*args: Any, **options: Any) -> Any:
        given = [a for a in args if isinstance(a, psycopg.Connection)]
        args = tuple(limited(a) if isinstance(a, str) and "search_path" in a else a for a in args)
        for connection in given:
            connection.execute("SET ROLE devflow_worker")
        try:
            return function(*args, **options)
        finally:
            for connection in given:
                connection.execute("RESET ROLE")

    return call


run_once = as_worker(worker.run_once)
run = as_worker(worker.run)
serve = as_worker(worker.serve)
sweep = as_worker(worker.sweep)
remove_sandboxes = as_worker(worker.remove_sandboxes)


MIGRATIONS = Path(__file__).resolve().parents[2] / "backend" / "migrations"
PROMPT = "secret prompt text"

pytestmark = needs_database


@pytest.fixture
def url() -> Iterator[str]:
    schema = sql.Identifier(f"worker_{uuid.uuid4().hex}")
    with psycopg.connect(URL, autocommit=True) as admin:
        admin.execute("SET lock_timeout = '10s'")
        admin.execute(sql.SQL("CREATE SCHEMA {}").format(schema))
        try:
            scoped = make_conninfo(URL, options=f"-c search_path={schema.as_string(admin)}")
            with psycopg.connect(scoped, autocommit=True) as conn:
                for path in sorted(MIGRATIONS.glob("*.sql")):
                    conn.execute(path.read_bytes())
            yield scoped
        finally:
            admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(schema))


@pytest.fixture
def conn(url: str) -> Iterator[psycopg.Connection]:
    with connect(url) as connection:
        yield connection


def seed(
    conn: psycopg.Connection, state: str = "queued", max_attempts: int = 5, prompt: str = PROMPT
) -> int:
    """A task as the API submits it: one queued event and a dispatch row."""
    user = one(
        conn,
        "INSERT INTO users (public_id, display_name, username, password_hash) "
        "VALUES (%s, 'User', %s, 'x') RETURNING id",
        (uuid.uuid4(), f"u{uuid.uuid4().hex}"),
    )
    workspace = one(
        conn,
        "INSERT INTO workspaces (public_id, name, owner_id) VALUES (%s, 'W', %s) RETURNING id",
        (uuid.uuid4(), user),
    )
    conn.execute(
        "INSERT INTO workspace_members (workspace_id, user_id, role) VALUES (%s, %s, 'owner')",
        (workspace, user),
    )
    cancelled = state == "cancelled"
    task = one(
        conn,
        "INSERT INTO tasks (public_id, workspace_id, owner_id, description, state, "
        "terminal_reason, finished_at) VALUES (%s, %s, %s, %s, %s, %s, "
        "CASE WHEN %s THEN now() END) RETURNING id",
        (
            uuid.uuid4(),
            workspace,
            user,
            prompt,
            state,
            "cancelled_by_request" if cancelled else None,
            cancelled,
        ),
    )
    conn.execute(
        "INSERT INTO task_events (task_id, seq, event_type, actor, to_state) "
        "VALUES (%s, 1, 'task.status_changed', 'principal_x', 'queued')",
        (task,),
    )
    conn.execute(
        "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES (%s, 'dispatch', %s)",
        (task, max_attempts),
    )
    return task


def one(conn: psycopg.Connection, query: Any, params: Any = None) -> Any:
    row = conn.execute(query, params).fetchone()
    assert row is not None
    return row[0] if len(row) == 1 else row


def rows(conn: psycopg.Connection, query: Any, params: Any = None) -> list[Any]:
    return conn.execute(query, params).fetchall()


class Raising(MockModel):
    def execute(self, task: str, step: Step, results: list[str]) -> str:
        raise RuntimeError(PROMPT)


class Poison:
    """A graph whose every call raises, like a job that crashes the run each time."""

    def get_state(self, config: Any) -> Any:
        raise RuntimeError("poisoned")

    invoke = get_state


class Checker:
    """Stands in for the runner when only the check runs."""

    def __init__(self, passes: bool = True, busy: int = 0) -> None:
        self.passes = passes
        self.busy = busy
        self.ran: list[ToolCall] = []

    def catalogue(self) -> dict[str, str]:
        return {}

    def run(self, task: str, call: ToolCall, *, new: bool) -> tuple[bool, str]:
        if self.busy:
            self.busy -= 1
            raise ToolBusy
        self.ran.append(call)
        return self.passes, "checked"


def with_check(conn: psycopg.Connection, task: int, source: str = "assert answer") -> None:
    conn.execute("UPDATE tasks SET check_script = %s WHERE id = %s", (source, task))


def work(
    url: str, conn: psycopg.Connection, model: Any = None, tools: Any = None, **options: Any
) -> bool:
    with postgres_checkpointer(limited(url)) as saver:
        graph = build_graph(model or MockModel([Step("plan the change")]), saver, tools=tools)
        return run_once(url, conn, graph, "worker-1", **options)


def test_a_queued_task_runs_to_completed(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn)
    assert work(url, conn)

    state = one(
        conn, "SELECT state, terminal_reason, attempt_count FROM tasks WHERE id = %s", (task,)
    )
    assert state == ("completed", "completed_partial", 1)
    attempt = one(
        conn, "SELECT outcome, ended_at IS NOT NULL FROM task_attempts WHERE task_id = %s", (task,)
    )
    assert attempt == ("succeeded", True)
    changes = rows(
        conn, "SELECT from_state, to_state, actor_type FROM task_transitions ORDER BY id"
    )
    assert changes == [("queued", "running", "worker"), ("running", "completed", "worker")]
    events = rows(
        conn,
        "SELECT seq, event_type, actor, to_state, attempt, payload::text FROM task_events ORDER BY seq",
    )
    assert [(e[0], e[1]) for e in events] == [
        (1, "task.status_changed"),
        (2, "task.status_changed"),
        (3, "task.status_changed"),
        (4, "task.completed"),
    ]
    assert [e[2] for e in events[1:]] == ["worker"] * 3
    assert [e[3] for e in events[1:3]] == ["running", "completed"]
    assert events[2][4] == 1
    assert all(PROMPT not in str(e) for e in events)
    done = one(conn, "SELECT payload FROM task_events WHERE event_type = 'task.completed'")
    assert done["truncated"] is False
    assert one(conn, "SELECT count(*) FROM audit_events WHERE actor_type = 'worker'") == 2
    outbox = one(conn, "SELECT status, delivered_at IS NOT NULL FROM outbox")
    assert outbox == ("delivered", True)
    assert not work(url, conn)


def test_a_cut_summary_is_marked_as_truncated(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn)
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "worker-1")
        worker.advance(conn, locked, "completed", "completed_verified", "x" * 201)
    payload = one(conn, "SELECT payload FROM task_events WHERE event_type = 'task.completed'")
    assert (len(payload["result_summary"]), payload["truncated"]) == (200, True)


def test_a_model_that_raises_ends_failed(
    url: str, conn: psycopg.Connection, caplog: pytest.LogCaptureFixture
) -> None:
    task = seed(conn)
    assert work(url, conn, Raising([Step("plan the change")]))

    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "internal_error")
    assert one(conn, "SELECT outcome FROM task_attempts") == "failed"
    last = one(
        conn,
        "SELECT event_type, payload->>'code', payload::text FROM task_events ORDER BY seq DESC LIMIT 1",
    )
    assert last[:2] == ("task.failed", "internal_error")
    assert PROMPT not in last[2]
    assert one(conn, "SELECT status FROM outbox") == "delivered"
    # The model's error text is the prompt: only its type may reach the log.
    assert "execute failed (RuntimeError)" in caplog.text
    assert PROMPT not in caplog.text


def test_two_workers_never_claim_one_row(url: str, conn: psycopg.Connection) -> None:
    seed(conn)
    with connect(url) as other:
        with conn.transaction():
            conn.execute("SELECT id FROM outbox FOR UPDATE")
            assert claim(other, "worker-2", 300) is None
        assert claim(conn, "worker-1", 300) is not None
        assert claim(other, "worker-2", 300) is None


def test_an_expired_lease_is_reclaimed(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn)
    # A worker claims and starts the task, then dies.
    assert claim(conn, "dead", 300) is not None
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "dead")
    assert claim(conn, "worker-1", 300) is None
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")

    assert work(url, conn)
    assert one(conn, "SELECT state FROM tasks") == "completed"
    assert rows(conn, "SELECT outcome FROM task_attempts") == [("succeeded",)]
    assert one(conn, "SELECT status, attempt_count FROM outbox") == ("delivered", 2)


def test_max_attempts_leads_to_dead_letter(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn, max_attempts=2)
    assert run_once(url, conn, Poison(), "worker-1", backoff_seconds=0)
    assert one(conn, "SELECT status, last_error_code FROM outbox") == ("pending", "RuntimeError")
    assert one(conn, "SELECT state FROM tasks") == "running"
    assert run_once(url, conn, Poison(), "worker-1", backoff_seconds=0)

    outbox = one(conn, "SELECT status, dead_lettered_at IS NOT NULL FROM outbox")
    assert outbox == ("dead_letter", True)
    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "retries_exhausted")
    assert (
        one(conn, "SELECT event_type FROM task_events ORDER BY seq DESC LIMIT 1") == "task.failed"
    )
    assert not run_once(url, conn, Poison(), "worker-1", backoff_seconds=0)


def test_a_lease_that_keeps_expiring_ends_in_dead_letter(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn, max_attempts=1)
    assert claim(conn, "dead", 300) is not None
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "dead")
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    assert run_once(url, conn, Poison(), "worker-1")
    assert one(conn, "SELECT status FROM outbox") == "dead_letter"
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == ("failed", "retries_exhausted")
    assert one(conn, "SELECT outcome FROM task_attempts") == "failed"


def test_a_dispatch_that_dead_letters_before_the_start_fails_the_task(
    url: str, conn: psycopg.Connection
) -> None:
    seed(conn, max_attempts=1)
    # A worker claims the job and dies before starting the task.
    assert claim(conn, "dead", 300) is not None
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    assert run_once(url, conn, Poison(), "worker-1")

    assert one(conn, "SELECT status FROM outbox") == "dead_letter"
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == ("failed", "retries_exhausted")
    assert rows(conn, "SELECT from_state, to_state FROM task_transitions") == [("queued", "failed")]
    assert events(conn) == ["task.status_changed", "task.status_changed", "task.failed"]
    assert one(conn, "SELECT count(*) FROM task_attempts") == 0


def test_a_dispatch_dead_lettered_after_a_cancel_leaves_the_task_cancelled(
    url: str, conn: psycopg.Connection
) -> None:
    seed(conn, state="cancelled", max_attempts=1)
    assert claim(conn, "dead", 300) is not None
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    assert run_once(url, conn, Poison(), "worker-1")

    assert one(conn, "SELECT state, version FROM tasks") == ("cancelled", 0)
    assert one(conn, "SELECT count(*) FROM task_events") == 1


def test_a_task_cancelled_before_the_claim_is_left_alone(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn, state="cancelled")
    assert work(url, conn)

    assert one(conn, "SELECT state, version FROM tasks WHERE id = %s", (task,)) == ("cancelled", 0)
    assert one(conn, "SELECT count(*) FROM task_events") == 1
    assert one(conn, "SELECT count(*) FROM task_attempts") == 0
    assert one(conn, "SELECT count(*) FROM checkpoints") == 0
    assert one(conn, "SELECT status FROM outbox") == "delivered"


def test_a_finished_run_whose_outcome_was_lost_is_recorded_once(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)
    model = MockModel([Step("plan the change")])
    # A worker starts the task and finishes the graph, then dies before recording it.
    assert claim(conn, "dead", 300) is not None
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "dead")
    with postgres_checkpointer(url) as saver:
        build_graph(model, saver).invoke(
            {"task": PROMPT}, {"configurable": {"thread_id": str(locked.public_id)}}
        )
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")

    assert work(url, conn, model)
    assert len(model.executed) == 1
    assert one(conn, "SELECT state FROM tasks") == "completed"
    assert one(conn, "SELECT count(*) FROM task_events WHERE event_type = 'task.completed'") == 1


def test_the_loop_runs_jobs_until_stopped(url: str, conn: psycopg.Connection) -> None:
    seed(conn)
    stop = threading.Event()
    timer = threading.Timer(1.0, stop.set)
    timer.start()
    run(url, stop)
    timer.cancel()
    assert one(conn, "SELECT state FROM tasks") == "completed"


def test_a_new_job_wakes_an_idle_worker_without_waiting_for_the_poll(
    url: str, conn: psycopg.Connection, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(worker, "POLL_SECONDS", 20.0)
    stop = threading.Event()
    loop = threading.Thread(target=run, args=(url, stop), daemon=True)
    loop.start()
    try:
        time.sleep(1)  # the loop has found nothing and is waiting
        task = seed(conn)
        deadline = time.monotonic() + 5
        query = "SELECT state FROM tasks WHERE id = %s"
        while one(conn, query, (task,)) != "completed" and time.monotonic() < deadline:
            time.sleep(0.05)
        assert one(conn, query, (task,)) == "completed"
    finally:
        stop.set()
        conn.execute("NOTIFY outbox")  # ends the long wait at once
        loop.join(timeout=30)
    assert not loop.is_alive()


OVERDUE = "UPDATE tasks SET state_changed_at = now() - interval '31 minutes'"


def test_the_sweep_fails_a_task_that_has_run_past_its_deadline(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)
    started_by_a_dead_worker(conn, task)
    assert sweep(conn) == 0

    conn.execute(OVERDUE)
    assert sweep(conn) == 1
    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "budget_exhausted")
    assert one(conn, "SELECT outcome FROM task_attempts") == "failed"


def test_a_run_that_passes_its_deadline_stops_before_the_next_step(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)

    class Slow(MockModel):
        def execute(self, task: str, step: Step, results: list[str]) -> str:
            with connect(url) as other:
                other.execute(OVERDUE)
            return super().execute(task, step, results)

    model = Slow([Step("one"), Step("two")])
    assert work(url, conn, model)
    assert len(model.executed) == 1
    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "budget_exhausted")
    assert one(conn, "SELECT status FROM outbox") == "delivered"


def test_the_loop_waits_for_the_migrations() -> None:
    schema = sql.Identifier(f"worker_{uuid.uuid4().hex}")
    with psycopg.connect(URL, autocommit=True) as admin:
        admin.execute(sql.SQL("CREATE SCHEMA {}").format(schema))
        scoped = make_conninfo(URL, options=f"-c search_path={schema.as_string(admin)}")
        stop = threading.Event()
        loop = threading.Thread(target=run, args=(scoped, stop))
        loop.start()
        try:
            time.sleep(1)  # the loop meets the missing tables first
            assert loop.is_alive()
            with connect(scoped) as conn:
                for path in sorted(MIGRATIONS.glob("*.sql")):
                    conn.execute(path.read_bytes())
                seed(conn)
                deadline = time.monotonic() + 30
                while one(conn, "SELECT state FROM tasks") != "completed":
                    assert time.monotonic() < deadline, "the worker never ran the task"
                    time.sleep(0.2)
        finally:
            stop.set()
            loop.join(timeout=30)
            admin.execute(sql.SQL("DROP SCHEMA {} CASCADE").format(schema))
        assert not loop.is_alive()


GATED = "[approval] " + PROMPT


def events(conn: psycopg.Connection) -> list[str]:
    return [row[0] for row in rows(conn, "SELECT event_type FROM task_events ORDER BY seq")]


def started_by_a_dead_worker(conn: psycopg.Connection, task: int) -> Any:
    assert claim(conn, "dead", 300) is not None
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "dead")
    return locked


def approve(conn: psycopg.Connection, task: int) -> None:
    """What the API's approve endpoint writes (backend/src/decisions.rs)."""
    with conn.transaction():
        conn.execute(
            "UPDATE approvals SET decision = 'approved', decided_at = now(), "
            "decided_by = (SELECT owner_id FROM tasks WHERE id = %s) WHERE task_id = %s",
            (task, task),
        )
        conn.execute("UPDATE tasks SET state = 'running' WHERE id = %s", (task,))
        conn.execute(
            "INSERT INTO task_events (task_id, seq, event_type, actor) "
            "SELECT %s, max(seq) + 1, 'approval.granted', 'principal_x' FROM task_events "
            "WHERE task_id = %s",
            (task, task),
        )
        conn.execute(
            "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES (%s, 'resume', 5)",
            (task,),
        )


def test_a_consequential_step_waits_for_approval(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn, prompt=GATED)
    model = MockModel([Step("plan the change")])
    assert work(url, conn, model)

    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "needs_approval"
    assert [step.description for step in model.executed] == ["plan the change"]
    gate = one(
        conn,
        "SELECT public_id, requested_by_type, requested_action, requested_scope, "
        "expires_at - requested_at, attempt_id IS NOT NULL FROM approvals",
    )
    assert gate[0].version == 7
    assert gate[1:4] == ("worker", "apply the change", "demo:no_side_effect")
    assert gate[4].total_seconds() == 86400
    assert gate[5]
    assert events(conn)[-2:] == ["task.status_changed", "approval.requested"]
    payload = one(conn, "SELECT payload FROM task_events WHERE event_type = 'approval.requested'")
    assert payload["approval_id"] == "appr_" + gate[0].hex
    assert set(payload) == {"approval_id", "scope", "requested_at", "expires_at", "summary"}
    assert PROMPT not in str(payload)
    assert one(conn, "SELECT status FROM outbox") == "delivered"

    approve(conn, task)
    assert work(url, conn, model)
    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "completed"
    assert [step.description for step in model.executed] == ["plan the change", "apply the change"]
    assert rows(conn, "SELECT status FROM outbox ORDER BY id") == [("delivered",), ("delivered",)]
    assert one(conn, "SELECT count(*) FROM task_attempts") == 1


def test_an_approval_processed_after_its_deadline_still_runs(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn, prompt=GATED)
    assert work(url, conn)
    approve(conn, task)
    conn.execute("UPDATE approvals SET expires_at = now() - interval '1 second'")
    assert sweep(conn) == 0
    assert work(url, conn)
    assert one(conn, "SELECT state FROM tasks") == "completed"
    assert one(conn, "SELECT expired_at FROM approvals") is None


def test_the_sweep_expires_an_overdue_gate(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn, prompt=GATED)
    assert work(url, conn)
    assert sweep(conn) == 0
    conn.execute("UPDATE approvals SET expires_at = now() - interval '1 second'")
    assert sweep(conn) == 1

    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "approval_expired")
    assert one(conn, "SELECT expired_at IS NOT NULL, decision FROM approvals") == (True, None)
    assert events(conn)[-3:] == ["approval.expired", "task.status_changed", "task.failed"]
    payload = one(conn, "SELECT payload FROM task_events WHERE event_type = 'approval.expired'")
    assert set(payload) == {"approval_id", "expired_at", "scope"}
    assert one(conn, "SELECT outcome FROM task_attempts") == "failed"
    assert sweep(conn) == 0


def test_a_restart_after_the_pause_was_checkpointed_records_it_once(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn, prompt=GATED)
    locked = started_by_a_dead_worker(conn, task)
    config: Any = {"configurable": {"thread_id": str(locked.public_id)}}
    with postgres_checkpointer(url) as saver:
        paused = build_graph(MockModel([]), saver).invoke({"task": GATED}, config)
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")

    assert work(url, conn)
    approval_id = paused["__interrupt__"][0].value["approval_id"]
    assert rows(conn, "SELECT public_id::text FROM approvals") == [(approval_id,)]
    assert one(conn, "SELECT state FROM tasks") == "needs_approval"


class Cancelling(MockModel):
    """Asks for cancellation, as the API does, while its first step runs."""

    def __init__(self, url: str, steps: list[Step]) -> None:
        super().__init__(steps)
        self.url = url

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        with psycopg.connect(self.url, autocommit=True) as other:
            other.execute("UPDATE tasks SET cancel_requested_at = now()")
            other.execute(
                "INSERT INTO task_events (task_id, seq, event_type, actor) "
                "SELECT task_id, max(seq) + 1, 'task.cancellation_requested', 'principal_x' "
                "FROM task_events GROUP BY task_id"
            )
        return super().execute(task, step, results)


def test_a_cancel_requested_mid_run_stops_before_the_next_step(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)
    model = Cancelling(url, [Step("one"), Step("two")])
    assert work(url, conn, model)

    assert [step.description for step in model.executed] == ["one"]
    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("cancelled", "cancelled_by_request")
    assert events(conn)[-2:] == ["task.status_changed", "task.cancelled"]
    seqs = [row[0] for row in rows(conn, "SELECT seq FROM task_events ORDER BY seq")]
    assert seqs == list(range(1, len(seqs) + 1))
    assert one(conn, "SELECT outcome FROM task_attempts") == "cancelled"
    assert one(conn, "SELECT status FROM outbox") == "delivered"


# A worker that stays inside its one step until it is killed.
STUCK = """
import sys, time
from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.graph import MockModel, Step, build_graph
from devflow_agent.worker import connect, run_once

class Stuck(MockModel):
    def execute(self, task, step, results):
        print("in step", flush=True)
        time.sleep(60)

with connect(sys.argv[1]) as conn, postgres_checkpointer(sys.argv[1]) as saver:
    run_once(sys.argv[1], conn, build_graph(Stuck([Step("plan the change")]), saver), "doomed")
"""


def test_a_killed_worker_leaves_a_job_that_another_one_finishes(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)
    doomed = subprocess.Popen(
        [sys.executable, "-c", STUCK, url],
        cwd=MIGRATIONS.parents[1] / "agent",
        stdout=subprocess.PIPE,
        text=True,
    )
    watchdog = threading.Timer(30, doomed.kill)
    watchdog.start()
    try:
        assert doomed.stdout is not None
        assert doomed.stdout.readline() == "in step\n"
    finally:
        watchdog.cancel()
        doomed.kill()
        doomed.wait()
    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "running"
    assert not work(url, conn)  # the dead worker's lease still holds

    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    assert work(url, conn)
    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "completed"
    assert one(conn, "SELECT status, attempt_count FROM outbox") == ("delivered", 2)


def test_a_checkpoint_lost_after_a_nodes_writes_is_recovered(
    url: str, conn: psycopg.Connection
) -> None:
    """A worker can die between saving a node's writes and saving the next checkpoint."""
    task = seed(conn)
    with postgres_checkpointer(url) as saver:
        put = saver.put

        def lose(config: Any, checkpoint: Any, metadata: Any, new_versions: Any) -> Any:
            if metadata["step"] >= 1:  # the checkpoint that follows the planner
                raise OSError("connection lost")
            return put(config, checkpoint, metadata, new_versions)

        saver.put = lose
        graph = build_graph(MockModel([Step("plan the change")]), saver)
        assert run_once(url, conn, graph, "worker-1", backoff_seconds=0)

    assert work(url, conn)
    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "completed"


def test_a_cancel_intent_ends_a_task_whose_worker_died(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn)
    started_by_a_dead_worker(conn, task)
    conn.execute("UPDATE tasks SET cancel_requested_at = now()")
    conn.execute(
        "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES (%s, 'cancel', 5)", (task,)
    )

    assert work(url, conn)
    # Until its lease runs out, the dead worker cannot be told from a slow one.
    assert one(conn, "SELECT state FROM tasks") == "running"
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    conn.execute("UPDATE outbox SET next_attempt_at = now()")
    assert work(url, conn) and work(url, conn) and not work(url, conn)
    assert one(conn, "SELECT state FROM tasks") == "cancelled"
    assert rows(conn, "SELECT DISTINCT status FROM outbox") == [("delivered",)]
    assert one(conn, "SELECT count(*) FROM checkpoints") == 0


@pytest.mark.parametrize("intent", ["resume", "cancel"])
def test_an_intent_for_a_task_that_moved_on_writes_nothing(
    url: str, conn: psycopg.Connection, intent: str
) -> None:
    task = seed(conn, state="cancelled")
    conn.execute("UPDATE outbox SET status = 'delivered', delivered_at = now()")
    conn.execute(
        "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES (%s, %s, 5)", (task, intent)
    )
    assert work(url, conn)
    assert one(conn, "SELECT version FROM tasks") == 0
    assert one(conn, "SELECT count(*) FROM task_events") == 1
    assert rows(conn, "SELECT status FROM outbox") == [("delivered",), ("delivered",)]


class Stealing(MockModel):
    """Another worker takes over the job while this one runs it."""

    def __init__(self, url: str, steps: list[Step]) -> None:
        super().__init__(steps)
        self.url = url

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        with psycopg.connect(self.url, autocommit=True) as other:
            other.execute("UPDATE outbox SET lease_owner = 'worker-2'")
        return super().execute(task, step, results)


def test_a_worker_that_lost_its_lease_writes_nothing(url: str, conn: psycopg.Connection) -> None:
    seed(conn, max_attempts=1)
    model = Stealing(url, [Step("one"), Step("two")])
    assert work(url, conn, model)

    assert len(model.executed) == 1
    assert one(conn, "SELECT state FROM tasks") == "running"
    assert one(conn, "SELECT status, lease_owner FROM outbox") == ("claimed", "worker-2")


class Slow(MockModel):
    """One step longer than the lease; meanwhile a second worker tries to claim the job."""

    def __init__(self, url: str, steps: list[Step]) -> None:
        super().__init__(steps)
        self.url = url
        self.stolen: list[Any] = []

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        time.sleep(2.5)
        with connect(self.url) as other:
            self.stolen.append(claim(other, "worker-2", 1))
        return super().execute(task, step, results)


def test_a_step_longer_than_the_lease_keeps_it(url: str, conn: psycopg.Connection) -> None:
    seed(conn)
    model = Slow(url, [Step("one")])
    assert work(url, conn, model, lease_seconds=1)

    assert model.stolen == [None]
    assert len(model.executed) == 1
    assert one(conn, "SELECT state FROM tasks") == "completed"
    assert one(conn, "SELECT status, lease_owner FROM outbox") == ("delivered", "worker-1")


class Held(MockModel):
    """Its first step waits until the test lets it go."""

    def __init__(self, steps: list[Step]) -> None:
        super().__init__(steps)
        self.entered, self.release = threading.Event(), threading.Event()

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        self.entered.set()
        assert self.release.wait(30)
        return super().execute(task, step, results)


def test_a_cancel_claimed_while_another_thread_runs_the_task_waits_for_it(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn)
    model = Held([Step("one"), Step("two")])

    def first() -> None:
        with connect(url) as own, postgres_checkpointer(url) as saver:
            run_once(url, own, build_graph(model, saver), "thread-a")

    a = threading.Thread(target=first)
    a.start()
    try:
        assert model.entered.wait(30)
        conn.execute("UPDATE tasks SET cancel_requested_at = now()")
        conn.execute(
            "INSERT INTO outbox (task_id, intent_type, max_attempts) VALUES (%s, 'cancel', 1)",
            (task,),
        )
        with postgres_checkpointer(url) as saver:
            assert run_once(url, conn, build_graph(MockModel([]), saver), "thread-b")
        # Thread A is still mid-step: nothing has acknowledged the cancel yet.
        assert one(conn, "SELECT state FROM tasks") == "running"
        cancel = "SELECT status, attempt_count FROM outbox WHERE intent_type = 'cancel'"
        assert one(conn, cancel) == ("pending", 0)
    finally:
        model.release.set()
        a.join(timeout=30)
    assert not a.is_alive()

    assert [step.description for step in model.executed] == ["one"]
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == (
        "cancelled",
        "cancelled_by_request",
    )
    assert one(conn, "SELECT outcome FROM task_attempts") == "cancelled"
    conn.execute("UPDATE outbox SET next_attempt_at = now()")
    assert work(url, conn)
    assert one(conn, cancel)[0] == "delivered"
    assert one(conn, "SELECT count(*) FROM task_events WHERE event_type = 'task.cancelled'") == 1


def test_serve_runs_jobs_on_several_threads(url: str, conn: psycopg.Connection) -> None:
    for _ in range(3):
        seed(conn)
    stop, result = threading.Event(), []
    loop = threading.Thread(target=lambda: result.append(serve(url, stop, 2, 30)))
    loop.start()
    try:
        deadline = time.monotonic() + 30
        while rows(conn, "SELECT DISTINCT state FROM tasks") != [("completed",)]:
            assert time.monotonic() < deadline, "the threads never ran the tasks"
            time.sleep(0.2)
    finally:
        stop.set()
        loop.join(timeout=40)
    assert result == [True]


def test_serve_stops_every_thread_when_one_fails(monkeypatch: pytest.MonkeyPatch) -> None:
    def fails(url: str, stop: threading.Event) -> None:
        raise psycopg.OperationalError("down")

    monkeypatch.setattr(worker, "run", fails)
    stop = threading.Event()
    assert not serve("unused", stop, threads=2, join_seconds=5)
    assert stop.is_set()


def test_serve_gives_up_on_a_stuck_thread_after_the_bound(monkeypatch: pytest.MonkeyPatch) -> None:
    stuck = threading.Event()
    monkeypatch.setattr(worker, "run", lambda url, stop: stuck.wait(30))
    stop = threading.Event()
    stop.set()
    began = time.monotonic()
    serve("unused", stop, threads=2, join_seconds=0.5)
    assert time.monotonic() - began < 5
    stuck.set()


class Looking(MockModel):
    """Records the task's stored stage from inside every step."""

    def __init__(self, url: str) -> None:
        super().__init__([Step("one"), Step("two")])
        self.url = url
        self.seen: list[str | None] = []

    def look(self) -> None:
        with connect(self.url) as other:
            self.seen.append(one(other, "SELECT stage FROM tasks"))

    def plan(self, task: str) -> list[Step]:
        self.look()
        return super().plan(task)

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        self.look()
        return super().execute(task, step, results)

    def answer(self, task: str, results: list[str]) -> str:
        self.look()
        return super().answer(task, results)


def test_the_stage_is_stored_while_each_step_runs(url: str, conn: psycopg.Connection) -> None:
    seed(conn)
    model = Looking(url)
    assert work(url, conn, model)

    assert model.seen == ["planning", "executing", "executing", "executing"]
    assert one(conn, "SELECT state, version FROM tasks") == ("completed", 2)
    assert events(conn) == [
        "task.status_changed",
        "task.status_changed",
        "task.status_changed",
        "task.completed",
    ]


def test_the_submission_request_id_reaches_the_worker_log_and_audit(
    url: str, conn: psycopg.Connection, caplog: pytest.LogCaptureFixture
) -> None:
    seed(conn)
    conn.execute("UPDATE tasks SET correlation_id = 'trace-1'")
    with caplog.at_level("INFO"):
        assert work(url, conn)

    public_id = one(conn, "SELECT public_id FROM tasks")
    lines = [line for line in caplog.messages if "request trace-1" in line]
    assert any("dispatch" in line for line in lines)
    assert any(f"task_{public_id.hex} is completed, attempt 1" in line for line in lines)
    assert PROMPT not in caplog.text
    assert rows(conn, "SELECT DISTINCT correlation_id FROM audit_events") == [("trace-1",)]


# ---- the model ----


def test_the_mock_is_the_default_model() -> None:
    assert isinstance(model_from_env({})(), MockModel)
    assert isinstance(model_from_env({"DEVFLOW_MODEL_PROVIDER": ""})(), MockModel)


def test_ollama_is_built_from_the_environment() -> None:
    built = model_from_env(
        {"DEVFLOW_MODEL_PROVIDER": "ollama", "DEVFLOW_OLLAMA_MODEL": "m", "DEVFLOW_OLLAMA_URL": ""}
    )()
    assert isinstance(built, OllamaModel)
    assert (built.model, built.endpoint) == ("m", "http://127.0.0.1:11434/api/chat")


@pytest.mark.parametrize(
    "env",
    [
        {"DEVFLOW_MODEL_PROVIDER": "openai"},
        {"DEVFLOW_MODEL_PROVIDER": "ollama"},
        {
            "DEVFLOW_MODEL_PROVIDER": "ollama",
            "DEVFLOW_OLLAMA_MODEL": "m",
            "DEVFLOW_OLLAMA_URL": "http://example.com",
        },
    ],
)
def test_a_bad_model_setting_is_refused(env: dict[str, str]) -> None:
    with pytest.raises(ValueError):
        model_from_env(env)


class Speaking(MockModel):
    def __init__(self, text: str) -> None:
        super().__init__([Step("one")])
        self.text = text

    def answer(self, task: str, results: list[str]) -> str:
        self.calls.append(Call("answer", "test", "m", 40, 20, 3, "ok"))
        return self.text


@pytest.mark.parametrize(
    ("text", "stored", "cut"),
    [("hello", "hello", False), ("x" * 8001, "x" * 8000, True), ("", None, False)],
)
def test_a_completed_task_keeps_its_answer(
    url: str, conn: psycopg.Connection, text: str, stored: str | None, cut: bool
) -> None:
    seed(conn)
    assert work(url, conn, Speaking(text))
    assert one(conn, "SELECT answer, answer_truncated FROM tasks") == (stored, cut)


def test_a_failed_check_keeps_no_answer_but_its_calls(url: str, conn: psycopg.Connection) -> None:
    with_check(conn, seed(conn))
    assert work(url, conn, Speaking("hello"), tools=Checker(False))
    assert one(conn, "SELECT state, answer FROM tasks") == ("failed", None)
    recorded = one(
        conn,
        "SELECT c.kind, c.provider, c.model, c.input_tokens, c.output_tokens, c.duration_ms, "
        "c.outcome, c.attempt_id = t.current_attempt_id "
        "FROM model_calls c JOIN tasks t ON t.id = c.task_id",
    )
    assert recorded == ("answer", "test", "m", 40, 20, 3, "ok", True)


def test_a_model_that_is_down_fails_the_task_and_is_recorded(
    url: str, conn: psycopg.Connection
) -> None:
    seed(conn)
    with socket.socket() as held:
        held.bind(("127.0.0.1", 0))
        down = OllamaModel(f"http://127.0.0.1:{held.getsockname()[1]}", "m", timeout=5)
        assert work(url, conn, down)
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == ("failed", "retries_exhausted")
    assert rows(conn, "SELECT kind, outcome FROM model_calls") == [("plan", "error")] * 2


def test_the_sweep_drops_the_checkpoints_of_finished_tasks_only(
    url: str, conn: psycopg.Connection
) -> None:
    seed(conn)
    assert work(url, conn)
    waiting = seed(conn, prompt="[approval] change")
    assert work(url, conn)
    finished_and_waiting = "SELECT count(DISTINCT thread_id) FROM checkpoints"
    assert one(conn, finished_and_waiting) == 2

    sweep(conn)

    kept = one(conn, "SELECT public_id::text FROM tasks WHERE id = %s", (waiting,))
    for table in ("checkpoints", "checkpoint_blobs", "checkpoint_writes"):
        found = rows(conn, f"SELECT DISTINCT thread_id FROM {table}")
        assert found in ([(kept,)], []), table
    assert one(conn, finished_and_waiting) == 1


# ---- tools ----


class Using(MockModel):
    """Writes a file, then is done."""

    def __init__(self) -> None:
        super().__init__([Step("write it")])

    def act(
        self,
        task: str,
        step: Step,
        results: list[str],
        observations: list[str],
        *,
        search: bool = False,
    ) -> Any:
        if not observations:
            return "write_file", {"path": "n.py", "content": "print(1)"}
        return "done"


class Box:
    def __init__(self) -> None:
        self.live: list[str] = []

    def run(self, task: str, call: Any, *, new: bool) -> tuple[bool, str]:
        self.live.append(task)
        return True, "written"

    def sandboxes(self) -> list[str]:
        return list(self.live)

    def remove(self, task: str) -> None:
        self.live.remove(task)


def test_a_tool_call_is_approved_audited_and_cleaned_up(url: str, conn: psycopg.Connection) -> None:
    task, box = seed(conn), Box()
    with postgres_checkpointer(url) as saver:
        graph = build_graph(Using(), saver, tools=box)  # type: ignore[arg-type]
        assert run_once(url, conn, graph, "worker-1")
        gate = one(
            conn,
            "SELECT public_id, requested_action, requested_scope #>> '{}', detail FROM approvals",
        )
        assert gate[1:] == ("write_file n.py (8 bytes)", "sandbox:write_file", "n.py\n\nprint(1)")
        assert "print(1)" not in str(rows(conn, "SELECT payload FROM task_events"))
        remove_sandboxes(conn, box)  # type: ignore[arg-type]
        assert box.live == []  # nothing ran yet

        approve(conn, task)
        assert run_once(url, conn, graph, "worker-1")
    assert one(conn, "SELECT state FROM tasks") == "completed"
    public = one(conn, "SELECT public_id FROM tasks").hex
    assert box.live == [public]
    audit = one(
        conn,
        "SELECT actor_type, outcome, payload->>'tool', length(payload->>'args_digest') "
        "FROM audit_events WHERE action = 'tool.invoked'",
    )
    assert audit == ("tool", "success", "write_file", 64)
    remove_sandboxes(conn, box)  # type: ignore[arg-type]
    assert box.live == []


def test_the_sandbox_of_a_running_task_is_kept(url: str, conn: psycopg.Connection) -> None:
    seed(conn)
    box = Box()
    box.live = [one(conn, "SELECT public_id FROM tasks").hex, "f" * 32]
    remove_sandboxes(conn, box)  # type: ignore[arg-type]
    # The unknown one is left to the runner.
    assert box.live == [one(conn, "SELECT public_id FROM tasks").hex, "f" * 32]


def test_tools_need_the_runner_settings() -> None:
    assert runner_from_env({}) is None
    assert runner_from_env({"DEVFLOW_RUNNER_URL": ""}) is None
    built = runner_from_env(
        {"DEVFLOW_RUNNER_URL": "http://127.0.0.1:8799", "DEVFLOW_RUNNER_TOKEN": "t" * 32}
    )
    assert built is not None
    with pytest.raises(ValueError):
        runner_from_env({"DEVFLOW_RUNNER_URL": "http://127.0.0.1:8799"})


def test_a_busy_runner_defers_the_job_without_counting_it(
    url: str, conn: psycopg.Connection
) -> None:
    task = seed(conn, max_attempts=1)

    class Busy(MockModel):
        def execute(self, task: str, step: Step, results: list[str]) -> str:
            raise ToolBusy

    assert work(url, conn, Busy([Step("one")]))
    assert one(conn, "SELECT state FROM tasks WHERE id = %s", (task,)) == "running"
    assert one(conn, "SELECT status, attempt_count FROM outbox") == ("pending", 0)


def test_checkpoints_without_a_task_are_dropped(url: str, conn: psycopg.Connection) -> None:
    """An erased task's thread has no task row left to find it by."""
    with postgres_checkpointer(url):
        pass
    conn.execute(
        "INSERT INTO checkpoint_writes (thread_id, checkpoint_id, task_id, idx, channel, blob) "
        "VALUES (%s, 'c', 't', 0, 'x', '')",
        (str(uuid.uuid4()),),
    )
    sweep(conn)
    assert one(conn, "SELECT count(*) FROM checkpoint_writes") == 0


def test_the_sandbox_of_an_erased_task_is_removed(url: str, conn: psycopg.Connection) -> None:
    erased, other = uuid.uuid4(), uuid.uuid4()
    conn.execute("INSERT INTO erased_sandboxes (public_id) VALUES (%s)", (erased,))
    box = Box()
    box.live = [erased.hex, other.hex]
    remove_sandboxes(conn, box)  # type: ignore[arg-type]
    assert box.live == [other.hex]
    assert one(conn, "SELECT count(*) FROM erased_sandboxes") == 0


# ---- the submitter's check (SR-20) ----

VERDICT = (
    "SELECT t.state, t.terminal_reason, t.check_output, "
    "(SELECT payload->>'verification_status' FROM task_events "
    "WHERE task_id = t.id AND event_type = 'task.completed') FROM tasks t"
)


def test_a_task_without_a_check_is_not_reported_as_checked(
    url: str, conn: psycopg.Connection
) -> None:
    seed(conn)
    assert work(url, conn, tools=Checker())
    assert one(conn, VERDICT) == ("completed", "completed_partial", None, "not_run")


@pytest.mark.parametrize(
    ("passes", "expected"),
    [
        (True, ("completed", "completed_verified", "checked", "passed")),
        (False, ("failed", "verification_failed", "checked", None)),
    ],
)
def test_the_check_is_run_and_its_outcome_recorded(
    url: str, conn: psycopg.Connection, passes: bool, expected: tuple[Any, ...]
) -> None:
    with_check(conn, seed(conn))
    runner = Checker(passes)
    assert work(url, conn, Speaking("done"), tools=runner)
    assert one(conn, VERDICT) == expected
    assert [(c.tool, c.args) for c in runner.ran] == [
        ("check", {"answer": "done", "content": "assert answer"})
    ]
    audit = one(
        conn,
        "SELECT payload->>'tool', outcome, payload::text FROM audit_events "
        "WHERE action = 'tool.invoked'",
    )
    assert audit[:2] == ("check", "success" if passes else "error")
    assert "assert answer" not in audit[2]


def test_a_full_runner_puts_the_check_off(url: str, conn: psycopg.Connection) -> None:
    with_check(conn, seed(conn))
    runner = Checker(busy=1)
    assert work(url, conn, tools=runner)
    assert one(conn, "SELECT state FROM tasks") == "running"
    conn.execute("UPDATE outbox SET next_attempt_at = now()")
    assert work(url, conn, tools=runner)
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == (
        "completed",
        "completed_verified",
    )
