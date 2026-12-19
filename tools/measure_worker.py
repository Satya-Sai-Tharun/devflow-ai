"""Queue wait and worker throughput, read from the task timestamps. Creates tasks: use a
throwaway database. See docs/PERFORMANCE.md for the recorded command.

    submit COUNT [MEAN_GAP_SECONDS]   POST tasks (TOKEN, BASE_URL)
    report                            wait for them to finish, then print (DEVFLOW_DATABASE_URL)
"""

import json
import os
import random
import sys
import time
import urllib.request
import uuid

import psycopg


def submit(count: int, gap: float) -> None:
    url = os.environ["BASE_URL"] + "/api/v1/tasks"
    for _ in range(count):
        headers = {
            "Authorization": f"Bearer {os.environ['TOKEN']}",
            "Content-Type": "application/json",
            "Idempotency-Key": uuid.uuid4().hex,
        }
        body = json.dumps({"prompt": "timing task"}).encode()
        urllib.request.urlopen(urllib.request.Request(url, body, headers), timeout=10).close()
        if gap:
            time.sleep(random.uniform(0, 2 * gap))  # jitter: do not beat with the poll interval


def report() -> None:
    with psycopg.connect(os.environ["DEVFLOW_DATABASE_URL"], autocommit=True) as conn:
        deadline = time.monotonic() + 600
        while conn.execute(
            "SELECT count(*) FROM tasks WHERE state IN ('queued', 'running')"
        ).fetchone() != (0,):
            if time.monotonic() > deadline:
                raise SystemExit("tasks still unfinished after 600 s")
            time.sleep(1)
        for name, span in [
            ("queue wait", "started_at - created_at"),
            ("run", "finished_at - started_at"),
        ]:
            row = conn.execute(
                "SELECT count(*), "
                "percentile_cont(ARRAY[0.5, 0.95, 0.99]) WITHIN GROUP "
                f"(ORDER BY extract(epoch FROM {span}) * 1000), "
                f"max(extract(epoch FROM {span}) * 1000) FROM tasks"
            ).fetchone()
            assert row is not None
            p50, p95, p99 = row[1]
            print(
                f"{name}: n={row[0]} p50={p50:.0f} p95={p95:.0f} p99={p99:.0f} max={row[2]:.0f} ms"
            )
        row = conn.execute(
            "SELECT count(*) FILTER (WHERE state <> 'completed'), "
            "count(*) / extract(epoch FROM max(finished_at) - min(started_at)) FROM tasks"
        ).fetchone()
        assert row is not None
        print(f"not completed: {row[0]}; drain rate: {row[1]:.1f} tasks/s")


if __name__ == "__main__":
    if sys.argv[1] == "submit":
        submit(int(sys.argv[2]), float(sys.argv[3]) if len(sys.argv) > 3 else 0)
    else:
        report()
