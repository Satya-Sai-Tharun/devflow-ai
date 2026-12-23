"""Tests for run.py, with the scripted model. Run from the repository:

    cargo build -p devflow-cli --features devflow-engine/fake-provider
    python evals/test_run.py
"""

import contextlib
import io
import json
import os
import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

import run

ROOT = Path(__file__).resolve().parent.parent
DEVFLOW = ROOT / "target" / "debug" / ("devflow.exe" if os.name == "nt" else "devflow")

# Passes when the agent has written `b.txt`.
HIDDEN = f'"{sys.executable}" hidden_check.py'
CHECK = 'import pathlib, sys\nsys.exit(0 if pathlib.Path("b.txt").read_text() == "x\\n" else 1)\n'


def call(name, **input):
    return {"calls": [{"name": name, "input": input}]}


def script(path):
    return [
        call("write_file", path=path, content="x\n"),
        call("finish", summary="Done"),
    ]


class Run(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.dir = Path(temp.name)
        task = self.dir / "tasks" / "add-b"
        for name, text in {
            "task.json": json.dumps(
                {
                    "language": "text",
                    "kind": "feature",
                    "prompt": "Add b.txt",
                    "check": "exit 0",
                    "hidden": HIDDEN,
                }
            ),
            "repo/a.txt": "one\n",
            "hidden/hidden_check.py": CHECK,
            "solution/b.txt": "x\n",
        }.items():
            (task / name).parent.mkdir(parents=True, exist_ok=True)
            (task / name).write_text(text, newline="\n")

    def run_py(self, *extra, script_=None):
        if script_ is not None:
            path = self.dir / "script.json"
            path.write_text(json.dumps(script_))
            os.environ["DEVFLOW_FAKE_SCRIPT"] = str(path)
            self.addCleanup(os.environ.pop, "DEVFLOW_FAKE_SCRIPT", None)
        args = [
            "--model", "m",
            "--devflow", str(DEVFLOW),
            "--tasks", str(self.dir / "tasks"),
            "--results", str(self.dir / "results"),
            "--runs", "1",
            *extra,
        ]
        with contextlib.redirect_stdout(io.StringIO()):
            code = run.main(args)
        files = list((self.dir / "results").glob("*.json"))
        return code, json.loads(files[0].read_text()) if files else None

    def test_the_hidden_check_decides(self):
        _, right = self.run_py("--yes", script_=script("b.txt"))
        self.assertEqual((right["summary"]["passed"], right["summary"]["runs"]), (1, 1))
        result = right["runs"][0]
        self.assertEqual(
            (result["task"], result["passed"], result["turns"], result["rounds"]),
            ("add-b", True, 2, 1),
        )
        self.assertEqual(result["cost_usd"], 0)
        self.assertIsInstance(result["tokens"], int)
        self.assertGreater(result["seconds"], 0)

    def test_the_agent_saying_it_is_done_is_not_enough(self):
        _, results = self.run_py("--yes", script_=script("c.txt"))
        self.assertEqual((results["summary"]["passed"], results["summary"]["runs"]), (0, 1))
        self.assertEqual(results["runs"][0]["reason"], "completed_verified")
        # Kept, so that a failure can be looked at.
        self.assertIn("c.txt", results["runs"][0]["diff"])

    def test_it_does_not_start_without_a_yes(self):
        stdin, sys.stdin = sys.stdin, io.StringIO()
        self.addCleanup(setattr, sys, "stdin", stdin)
        code, results = self.run_py(script_=script("b.txt"))
        self.assertEqual((code, results), (2, None))

    def test_a_task_that_could_pass_the_total_limit_is_not_started(self):
        code, results = self.run_py(
            "--yes", "--task-cost", "1", "--total-cost", "0.5", script_=script("b.txt")
        )
        self.assertEqual((code, results["runs"]), (1, []))
        self.assertIn("limit", results["stopped"])

    def test_an_unknown_cost_ends_the_run(self):
        real = run.attempt
        self.addCleanup(setattr, run, "attempt", real)
        run.attempt = lambda task, args: {"task": task.name, "passed": True, "cost_usd": None}
        code, results = self.run_py("--yes", "--runs", "3")
        self.assertEqual((code, len(results["runs"])), (1, 1))
        self.assertIn("unknown", results["stopped"])

    def judged(self, passing, names=15, *extra):
        """The summary when task N passes in `passing(N)` of its runs."""
        one = self.dir / "tasks" / "add-b"
        for n in range(1, names):
            shutil.copytree(one, self.dir / "tasks" / f"more-{n:02}")
        order = sorted(p.name for p in (self.dir / "tasks").iterdir())
        seen = {}

        def attempt(task, args):
            seen[task.name] = seen.get(task.name, 0) + 1
            passed = seen[task.name] <= passing(order.index(task.name))
            return {"task": task.name, "passed": passed, "cost_usd": 0}

        self.addCleanup(setattr, run, "attempt", run.attempt)
        run.attempt = attempt
        return self.run_py("--yes", "--runs", "3", *extra)[1]["summary"]

    def test_a_task_passes_when_2_of_its_3_runs_pass(self):
        summary = self.judged(lambda n: 2 if n < 10 else 1)
        self.assertEqual((summary["tasks_passed"], summary["tasks"]), (10, 15))
        self.assertIs(summary["meets_mark"], True)

    def test_9_tasks_miss_the_mark_however_many_runs_pass(self):
        summary = self.judged(lambda n: 3 if n < 9 else 1)
        self.assertEqual((summary["tasks_passed"], summary["passed"]), (9, 33))
        self.assertIs(summary["meets_mark"], False)

    def test_part_of_the_tasks_gets_no_verdict(self):
        self.assertIsNone(self.judged(lambda n: 3, 14)["meets_mark"])

    def test_one_run_each_counts_no_task(self):
        _, results = self.run_py("--yes", script_=script("b.txt"))
        self.assertEqual((results["summary"]["tasks_passed"], results["summary"]["meets_mark"]), (None, None))

    def test_verify_finds_a_hidden_check_that_passes_too_early(self):
        args = ["--verify", "--tasks", str(self.dir / "tasks")]
        with contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(run.main(args), 0)
        (self.dir / "tasks" / "add-b" / "repo" / "b.txt").write_text("x\n", newline="\n")
        with contextlib.redirect_stdout(io.StringIO()) as said:
            self.assertEqual(run.main(args), 1)
        self.assertIn("add-b", said.getvalue())


if __name__ == "__main__":
    unittest.main()
