"""Durable checkpoints. Needs a migrated, local database whose name ends in `_test`."""

import os
import uuid
from typing import Any
from urllib.parse import urlsplit

import psycopg
import pytest
from langgraph.checkpoint.postgres.base import MIGRATIONS

from devflow_agent.checkpoint import postgres_checkpointer
from devflow_agent.graph import MockModel, Step, build_graph, expire_if_overdue, resume

RISKY = Step("write to the repository", consequential=True)
URL = os.environ.get("DEVFLOW_DATABASE_URL", "")


def test_library_schema_matches_the_sqlx_migration() -> None:
    # A change here means a new SQLx migration is needed (ADR 0014).
    assert len(MIGRATIONS) == 10


def is_disposable(url: str) -> bool:
    parts = urlsplit(url)
    local = parts.hostname in ("localhost", "127.0.0.1", "::1")
    production = os.environ.get("DEVFLOW_ENV") == "production"
    return local and not production and parts.path.endswith("_test")


needs_database = pytest.mark.skipif(not is_disposable(URL), reason="needs a local *_test database")


def new_config() -> Any:
    return {"configurable": {"thread_id": str(uuid.uuid4())}}


def pause(config: Any) -> Any:
    with postgres_checkpointer(URL) as saver:
        graph = build_graph(MockModel([RISKY]), saver, clock=lambda: 1000.0)
        return graph.invoke({"task": "demo"}, config)["__interrupt__"][0].value


@needs_database
def test_stored_objects_of_unknown_types_are_not_rebuilt() -> None:
    with postgres_checkpointer(URL) as saver:
        loaded = saver.serde.loads_typed(saver.serde.dumps_typed(Step("x")))
    assert not isinstance(loaded, Step)


@needs_database
def test_paused_task_resumes_after_a_restart() -> None:
    config = new_config()
    request = pause(config)
    model = MockModel([RISKY])
    with postgres_checkpointer(URL) as saver:
        graph = build_graph(model, saver, clock=lambda: 1001.0)
        answer = {
            "approval_id": request["approval_id"],
            "decision": "approved",
            "decided_by": "user-1",
        }
        state = resume(graph, config, answer)
    assert state["status"] == "completed"
    assert model.executed == [RISKY]


@needs_database
def test_overdue_task_expires_after_a_restart() -> None:
    config = new_config()
    request = pause(config)
    model = MockModel([RISKY])
    with postgres_checkpointer(URL) as saver:
        graph = build_graph(model, saver, clock=lambda: request["expires_at"])
        state = expire_if_overdue(graph, config, now=request["expires_at"])
    assert state is not None
    assert state["terminal_reason"] == "approval_expired"
    assert model.executed == []


@needs_database
def test_setup_finds_nothing_to_do() -> None:
    with postgres_checkpointer(URL) as saver:
        saver.setup()
    with psycopg.connect(URL) as connection:
        row = connection.execute("SELECT max(v) FROM checkpoint_migrations").fetchone()
    assert row is not None
    assert row[0] == 9
