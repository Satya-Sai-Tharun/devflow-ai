"""Durable checkpoints in PostgreSQL.

SQLx migrations in backend/ own the tables (ADR 0014): never call setup().
"""

from collections.abc import Iterator
from contextlib import contextmanager

from langgraph.checkpoint.postgres import PostgresSaver
from langgraph.checkpoint.serde.jsonplus import JsonPlusSerializer


@contextmanager
def postgres_checkpointer(url: str) -> Iterator[PostgresSaver]:
    with PostgresSaver.from_conn_string(url) as saver:
        # Stored rows are untrusted: rebuild only LangGraph's known-safe types.
        saver.serde = JsonPlusSerializer(allowed_msgpack_modules=None)
        yield saver
