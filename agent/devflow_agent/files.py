"""Search over the text files of a task's workspace (the `search_files` tool).

The workspace comes from the task's row, never from the model, and the worker only reads.
"""

import uuid
from typing import LiteralString

import psycopg

MAX_OUTPUT_BYTES = 16_384

_WORKSPACE: LiteralString = "(SELECT workspace_id FROM tasks WHERE public_id = %s)"
# Any of the query's words matches; `plainto_tsquery` makes them safe to re-read as a query.
_SEARCH = f"""
SELECT f.name, c.first_line, c.body
FROM file_chunks c
JOIN workspace_files f ON f.id = c.file_id,
     (SELECT replace(plainto_tsquery('simple', %s)::text, '&', '|')::tsquery AS words) q
WHERE f.workspace_id = {_WORKSPACE} AND c.search @@ q.words
ORDER BY ts_rank(c.search, q.words) DESC, f.name, c.ordinal
LIMIT 5
"""


class Files:
    def __init__(self, url: str) -> None:
        self.url = url

    def _rows(self, sql: LiteralString, params: tuple[object, ...]) -> list[tuple]:
        with psycopg.connect(self.url, autocommit=True, connect_timeout=10) as conn:
            return conn.execute(sql, params).fetchall()

    def any(self, task: str) -> bool:
        """Whether the task's workspace holds a file. `task` is the task's public ID in hex."""
        sql = f"SELECT 1 FROM workspace_files WHERE workspace_id = {_WORKSPACE} LIMIT 1"
        return bool(self._rows(sql, (uuid.UUID(task),)))

    def search(self, task: str, query: str) -> str:
        rows = self._rows(_SEARCH, (query, uuid.UUID(task)))
        found = "\n\n".join(f"{name} (from line {line}):\n{body}" for name, line, body in rows)
        data = found.encode()[:MAX_OUTPUT_BYTES]
        return data.decode(errors="ignore") or "no file matches"
