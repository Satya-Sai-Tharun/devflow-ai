"""The worker against PostgreSQL: each test gets a fresh schema with every migration applied."""

import threading
import uuid
from collections.abc import Iterator
from pathlib import Path
from typing import Any

import psycopg
import pytest
from psycopg import sql
from psycopg.conninfo import make_conninfo

from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.graph import MockModel, Step, build_graph
from devflow_agent.worker import claim, connect, lock_task, run, run_once, start
from tests.test_postgres import URL, needs_database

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


def seed(conn: psycopg.Connection, state: str = "queued", max_attempts: int = 5) -> int:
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
            PROMPT,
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
    def execute(self, step: Step) -> str:
        raise RuntimeError(PROMPT)


class Poison:
    """A graph whose every call raises, like a job that crashes the run each time."""

    def get_state(self, config: Any) -> Any:
        raise RuntimeError("poisoned")

    invoke = get_state


def work(url: str, conn: psycopg.Connection, model: Any = None, **options: Any) -> bool:
    with postgres_checkpointer(url) as saver:
        graph = build_graph(model or MockModel([Step("plan the change")]), saver)
        return run_once(conn, graph, "worker-1", **options)


def test_a_queued_task_runs_to_completed(url: str, conn: psycopg.Connection) -> None:
    task = seed(conn)
    assert work(url, conn)

    state = one(
        conn, "SELECT state, terminal_reason, attempt_count FROM tasks WHERE id = %s", (task,)
    )
    assert state == ("completed", "completed_verified", 1)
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
    assert one(conn, "SELECT count(*) FROM audit_events WHERE actor_type = 'worker'") == 2
    outbox = one(conn, "SELECT status, delivered_at IS NOT NULL FROM outbox")
    assert outbox == ("delivered", True)
    assert not work(url, conn)


def test_a_model_that_raises_ends_failed(url: str, conn: psycopg.Connection) -> None:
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
    assert run_once(conn, Poison(), "worker-1", backoff_seconds=0)
    assert one(conn, "SELECT status, last_error_code FROM outbox") == ("pending", "RuntimeError")
    assert one(conn, "SELECT state FROM tasks") == "running"
    assert run_once(conn, Poison(), "worker-1", backoff_seconds=0)

    outbox = one(conn, "SELECT status, dead_lettered_at IS NOT NULL FROM outbox")
    assert outbox == ("dead_letter", True)
    state = one(conn, "SELECT state, terminal_reason FROM tasks WHERE id = %s", (task,))
    assert state == ("failed", "retries_exhausted")
    assert (
        one(conn, "SELECT event_type FROM task_events ORDER BY seq DESC LIMIT 1") == "task.failed"
    )
    assert not run_once(conn, Poison(), "worker-1", backoff_seconds=0)


def test_a_lease_that_keeps_expiring_ends_in_dead_letter(conn: psycopg.Connection) -> None:
    task = seed(conn, max_attempts=1)
    assert claim(conn, "dead", 300) is not None
    with conn.transaction():
        locked = lock_task(conn, task)
        assert locked is not None
        start(conn, locked, "dead")
    conn.execute("UPDATE outbox SET lease_expires_at = now() - interval '1 second'")
    assert run_once(conn, Poison(), "worker-1")
    assert one(conn, "SELECT status FROM outbox") == "dead_letter"
    assert one(conn, "SELECT state, terminal_reason FROM tasks") == ("failed", "retries_exhausted")
    assert one(conn, "SELECT outcome FROM task_attempts") == "failed"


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
