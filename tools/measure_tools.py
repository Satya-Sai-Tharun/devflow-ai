"""Latency of the agent's tools on this machine (Milestone 9).

From `agent/`, with Docker, the pinned image and a migrated throwaway database:

    DEVFLOW_DATABASE_URL=postgres://... uv run python ../tools/measure_tools.py

It starts its own runner, adds a workspace with 20 MiB of files and leaves it in the database.
"""

import json
import os
import random
import statistics
import tempfile
import threading
import time
import uuid
from collections.abc import Callable
from pathlib import Path

import psycopg

from devflow_agent import runner
from devflow_agent.files import Files
from devflow_agent.tools import RunnerClient, ToolCall

STUB = """
import json, sys
for line in sys.stdin:
    m = json.loads(line)
    if "id" in m:
        result = {"content": [{"type": "text", "text": "ok"}]}
        print(json.dumps({"jsonrpc": "2.0", "id": m["id"], "result": result}), flush=True)
"""


def measure(name: str, times: int, work: Callable[[], object]) -> None:
    taken = []
    for _ in range(times):
        began = time.perf_counter()
        work()
        taken.append((time.perf_counter() - began) * 1000)
    cuts = statistics.quantiles(taken, n=100)
    print(
        f"{name}: n={times} p50 {cuts[49]:.0f} ms, p95 {cuts[94]:.0f} ms, max {max(taken):.0f} ms"
    )


def corpus(url: str) -> str:
    """A task in a workspace at the file limits: 20 files of 1 MiB. Returns its ID in hex."""
    words = [f"word{n}" for n in range(5_000)]
    chosen = random.Random(1)
    task = uuid.uuid4()
    with psycopg.connect(url) as conn:
        user = conn.execute(
            "INSERT INTO users (public_id, display_name, username, password_hash) "
            "VALUES (%s, 'measure', %s, '!') RETURNING id",
            (uuid.uuid4(), f"measure-{task.hex}"),
        ).fetchone()
        assert user
        workspace = conn.execute(
            "INSERT INTO workspaces (public_id, name, owner_id) VALUES (%s, 'm', %s) RETURNING id",
            (uuid.uuid4(), user[0]),
        ).fetchone()
        assert workspace
        conn.execute(
            "INSERT INTO tasks (public_id, workspace_id, owner_id, state) "
            "VALUES (%s, %s, %s, 'queued')",
            (task, workspace[0], user[0]),
        )
        for number in range(20):
            file = conn.execute(
                "INSERT INTO workspace_files (public_id, workspace_id, uploaded_by, name, "
                "size_bytes, sha256) VALUES (%s, %s, %s, %s, 1048576, '') RETURNING id",
                (uuid.uuid4(), workspace[0], user[0], f"{number}.txt"),
            ).fetchone()
            assert file
            for ordinal in range(1, 525):  # 524 chunks of 2,000 characters are about 1 MiB
                body = " ".join(chosen.choices(words, k=230))[:2_000]
                conn.execute(
                    "INSERT INTO file_chunks (file_id, ordinal, first_line, body) "
                    "VALUES (%s, %s, %s, %s)",
                    (file[0], ordinal, ordinal, body),
                )
        conn.commit()
        conn.execute("ANALYZE file_chunks")
    return task.hex


def main() -> None:
    url = os.environ["DEVFLOW_DATABASE_URL"]
    token = uuid.uuid4().hex + uuid.uuid4().hex
    with tempfile.TemporaryDirectory() as folder:
        config = Path(folder) / "mcp.json"
        image = "python@" + runner.IMAGE.split("@")[1]
        server = {"image": image, "command": ["python", "-c", STUB], "tools": {"echo": "Echo."}}
        config.write_text(json.dumps({"servers": {"stub": server}}))
        http = runner.build(("127.0.0.1", 0), token, mcp_config=config)
    threading.Thread(target=http.serve_forever, daemon=True).start()
    client = RunnerClient(f"http://127.0.0.1:{http.server_address[1]}", token)
    sandbox = uuid.uuid4().hex
    write = ToolCall("write_file", {"path": "a.py", "content": "print(1)"})
    read = ToolCall("read_file", {"path": "a.py"})
    run = ToolCall("run_python", {"path": "a.py", "content": "print(1)"})
    echo = ToolCall("stub.echo", {"arguments": "{}"})
    try:
        began = time.perf_counter()
        client.run(sandbox, write, new=True)
        print(f"first write, sandbox started: {(time.perf_counter() - began) * 1000:.0f} ms")
        measure("write_file", 50, lambda: client.run(sandbox, write, new=False))
        measure("read_file", 50, lambda: client.run(sandbox, read, new=False))
        measure("run_python", 50, lambda: client.run(sandbox, run, new=False))
        measure("MCP call, one container each", 30, lambda: client.run(sandbox, echo, new=False))
    finally:
        client.remove(sandbox)
        http.shutdown()
    task, files = corpus(url), Files(url)
    rare = "word17 word4211 word999"
    measure("search_files, 20 MiB, three words", 100, lambda: files.search(task, rare))


if __name__ == "__main__":
    main()
