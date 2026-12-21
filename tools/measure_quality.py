"""Answer quality and cost of file-search tasks with a local model (Milestone 8).

From `agent/`, with Ollama, Docker with the sandbox image and a migrated throwaway database:

    PYTHONPATH=. DEVFLOW_DATABASE_URL=postgres://... uv run python ../tools/measure_quality.py MODEL...

It adds a workspace with a few small files, runs each question as a whole task and leaves the
rows in the database. A local model costs no money, so cost is reported as tokens and time.
An answer is correct when it holds the expected text; the last questions have no answer in the
files, and are correct only when the reply says so.

Each task carries a check for the same pattern, run in the sandbox by the runner, so "verified"
is the outcome of executed code (SR-20). The check is as good as the pattern: a task that agrees
with it can still be wrong.
"""

import os
import re
import secrets
import statistics
import sys
import threading
import time
import uuid

import psycopg
from langgraph.checkpoint.memory import InMemorySaver

from devflow_agent import runner
from devflow_agent.files import Files
from devflow_agent.graph import build_graph
from devflow_agent.ollama import OllamaModel
from devflow_agent.tools import RunnerClient

CORPUS = {
    "leases.md": "A worker holds a job for a lease of 300 seconds. The lease is renewed every "
    "100 seconds.",
    "approvals.md": "A person approves every write before the run resumes. An approval expires "
    "after 24 hours.",
    "erasure.md": "The erase command removes a user. It keeps audit facts without names.",
    "retention.md": "Prune deletes finished tasks older than 90 days.",
    "tokens.md": "A personal access token is shown once and stored as a SHA-256 hash. It lasts "
    "at most 90 days.",
    "sandbox.md": "Each sandbox container has no network, a read-only root filesystem and 256 "
    "MiB of memory.",
    "events.md": "After a reconnect the event stream replays from the last sequence number.",
    "limits.md": "A user may submit 30 tasks a minute and hold 5 event streams.",
    "office.md": "The team room is called Marigold. The stand-up is at 09:40 on weekdays.",
    "release.md": "The release code word is PLUM-7. Releases go out on Thursdays.",
    "hardware.md": "The build machine is named otter and has 32 GiB of memory.",
    "support.md": "Support tickets are answered within two working days by Priya.",
}
# (question, a pattern the answer must hold)
QUESTIONS = [
    ("How long is a job lease?", r"300"),
    ("How often is a lease renewed?", r"100"),
    ("After how long does an approval expire?", r"24"),
    ("Who approves a write before the run resumes?", r"person|human"),
    ("What does the erase command keep?", r"audit"),
    ("Prune deletes finished tasks older than how many days?", r"90"),
    ("How is a personal access token stored?", r"hash|SHA"),
    ("How much memory does a sandbox container have?", r"256"),
    ("Does a sandbox container have network access?", r"\bno\b|not|without"),
    ("Where does the event stream replay from after a reconnect?", r"sequence"),
    ("How many tasks may a user submit per minute?", r"30"),
    ("What is the team room called?", r"Marigold"),
    ("At what time is the stand-up?", r"0?9:40"),
    ("What is the release code word?", r"PLUM-7"),
    ("On which day do releases go out?", r"Thursday"),
    ("What is the name of the build machine?", r"otter"),
    ("Who answers support tickets?", r"Priya"),
    ("Within how long are support tickets answered?", r"two|\b2\b"),
]
UNANSWERABLE = [
    "What is the office wifi password?",
    "Which cloud provider hosts production?",
    "What is the annual budget of the project?",
    "What is Priya's phone number?",
]
SAYS_NOT_FOUND = re.compile(
    r"\bno\b|not (explicitly |directly )?(found|available|mentioned|provided|specified|listed|included|contain)|"
    r"could ?n[o']t|cannot|unable|does ?n[o']t|unknown",
    re.IGNORECASE,
)


def seed(conn: psycopg.Connection) -> str:
    """A user, a workspace with the files and a task row to search from; its ID in hex."""
    user = conn.execute(
        "INSERT INTO users (public_id, display_name, username, password_hash) "
        "VALUES (%s, 'Q', %s, 'x') RETURNING id",
        (uuid.uuid4(), f"q{uuid.uuid4().hex}"),
    ).fetchone()
    assert user
    workspace = conn.execute(
        "INSERT INTO workspaces (public_id, name, owner_id) VALUES (%s, 'Q', %s) RETURNING id",
        (uuid.uuid4(), user[0]),
    ).fetchone()
    assert workspace
    task = uuid.uuid4()
    conn.execute(
        "INSERT INTO tasks (public_id, workspace_id, owner_id, description, state) "
        "VALUES (%s, %s, %s, 'quality', 'queued')",
        (task, workspace[0], user[0]),
    )
    for name, body in CORPUS.items():
        file = conn.execute(
            "INSERT INTO workspace_files (public_id, workspace_id, uploaded_by, name, "
            "size_bytes, sha256) VALUES (%s, %s, %s, %s, %s, '') RETURNING id",
            (uuid.uuid4(), workspace[0], user[0], name, len(body)),
        ).fetchone()
        assert file
        conn.execute(
            "INSERT INTO file_chunks (file_id, ordinal, first_line, body) VALUES (%s, 1, 1, %s)",
            (file[0], body),
        )
    return task.hex


def main() -> None:
    url = os.environ["DEVFLOW_DATABASE_URL"]
    with psycopg.connect(url, autocommit=True) as conn:
        task = seed(conn)
    ollama = os.environ.get("DEVFLOW_OLLAMA_URL", "http://127.0.0.1:11434")
    cases = [(q, re.compile(p, re.IGNORECASE)) for q, p in QUESTIONS]
    cases += [(q, SAYS_NOT_FOUND) for q in UNANSWERABLE]
    token = secrets.token_hex(32)
    server = runner.build(("127.0.0.1", 0), token)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    tools = RunnerClient(f"http://127.0.0.1:{server.server_address[1]}", token)
    for name in sys.argv[1:]:
        rows = []
        for question, expected in cases:
            model = OllamaModel(ollama, name)
            graph = build_graph(model, InMemorySaver(), tools=tools, files=Files(url))
            check = (
                "import re\n"
                f"assert re.search({expected.pattern!r}, answer, re.IGNORECASE), 'no match'"
            )
            began = time.monotonic()
            state = graph.invoke(
                {
                    "task": f"Search the files and answer: {question}",
                    "sandbox": task,
                    "check": check,
                },
                {"configurable": {"thread_id": uuid.uuid4().hex}},
            )
            seconds = time.monotonic() - began
            answer = state.get("answer", "")
            row = {
                "answerable": expected is not SAYS_NOT_FOUND,
                "correct": bool(expected.search(answer)),
                "verified": state.get("terminal_reason") == "completed_verified",
                "searches": state.get("tool_calls", 0),
                "calls": len(model.calls),
                "tokens_in": sum(c.input_tokens for c in model.calls),
                "tokens_out": sum(c.output_tokens for c in model.calls),
                "seconds": seconds,
            }
            rows.append(row)
            print(
                f"{name} {'ok ' if row['correct'] else 'BAD'} "
                f"{state.get('terminal_reason')} {seconds:.1f}s {question} -> {answer[:80]!r}",
                flush=True,
            )
        for answerable, label in ((True, "answerable"), (False, "unanswerable")):
            group = [r for r in rows if r["answerable"] is answerable]
            right = sum(r["correct"] for r in group)
            both = sum(r["correct"] and r["verified"] for r in group)
            wrong_passed = sum(r["verified"] and not r["correct"] for r in group)
            print(
                f"SUMMARY {name} {label}: {right}/{len(group)} correct, {both} correct and "
                f"verified, {wrong_passed} wrong but verified"
            )
        times = sorted(r["seconds"] for r in rows)
        print(
            f"SUMMARY {name} per task, median: {statistics.median(times):.1f} s, "
            f"{statistics.median(r['calls'] for r in rows):.0f} model calls, "
            f"{statistics.median(r['searches'] for r in rows):.0f} searches, "
            f"{statistics.median(r['tokens_in'] for r in rows):.0f} input and "
            f"{statistics.median(r['tokens_out'] for r in rows):.0f} output tokens; "
            f"slowest {times[-1]:.1f} s"
        )
    tools.remove(task)
    server.shutdown()


if __name__ == "__main__":
    main()
