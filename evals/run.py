#!/usr/bin/env python3
"""Measures the agent on the tasks in evals/tasks. See evals/README.md."""

import argparse
import datetime
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

HERE = Path(__file__).resolve().parent
MINUTES = 30
# The owner's pass mark: 10 of the 15 open tasks, each passing 2 of its 3 runs.
MARK, TASKS, RUNS, NEEDED = 10, 15, 3, 2


def sh(args, cwd, env=None, check=True, timeout=600, shell=False):
    return subprocess.run(
        args,
        cwd=cwd,
        env=env,
        check=check,
        timeout=timeout,
        shell=shell,
        stdin=subprocess.DEVNULL,
        capture_output=True,
        encoding="utf-8",
        errors="replace",
    )


def clean_env(data=None):
    env = dict(os.environ, PYTHONDONTWRITEBYTECODE="1")
    if data:
        env["DEVFLOW_DATA_DIR"] = str(data)
    return env


def repository(task, at):
    """The task's repository, with one commit."""
    shutil.copytree(task / "repo", at)
    for args in (
        ["init", "-q"],
        ["config", "user.name", "eval"],
        ["config", "user.email", "eval@example.invalid"],
        ["config", "core.autocrlf", "false"],
        ["add", "-A"],
        ["commit", "-qm", "start"],
    ):
        sh(["git", *args], at)


def hidden_passes(task, spec, repo):
    """Copies the hidden files in and runs the hidden command. The agent is done."""
    if (task / "hidden").is_dir():
        shutil.copytree(task / "hidden", repo, dirs_exist_ok=True)
    try:
        done = sh(spec["hidden"], repo, clean_env(), check=False, shell=True)
    except subprocess.TimeoutExpired:
        return False
    return done.returncode == 0


def spec_of(task):
    return json.loads((task / "task.json").read_text(encoding="utf-8"))


def attempt(task, args):
    spec = spec_of(task)
    started = time.monotonic()
    result = {"task": task.name, "language": spec["language"], "kind": spec["kind"]}
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
        repo = Path(temp) / "repo"
        repository(task, repo)
        env = clean_env(Path(temp) / "data")

        def devflow(*command, **kwargs):
            return sh([args.devflow, *command], repo, env, **kwargs)

        add = ["provider", "add", args.provider, "--model", args.model]
        devflow(*add, *(["--url", args.url] if args.url else []))
        devflow("project", "add", "--check", f"check={spec['check']}")
        command = [
            "--json", "run", spec["prompt"],
            "--max-cost", str(args.task_cost),
            "--yes-to", spec["check"],
            "--decline-others",
        ]
        try:
            ran = devflow(*command, check=False, timeout=MINUTES * 60)
        except subprocess.TimeoutExpired:
            return result | {"passed": False, "reason": "timeout", "cost_usd": None}
        result["seconds"] = round(time.monotonic() - started, 1)
        ends = [v for v in map(json.loads, ran.stdout.splitlines()) if v.get("kind") == "task"]
        if not ends:
            error = ran.stderr.strip()[-500:]
            return result | {"passed": False, "reason": error, "cost_usd": None}
        end = ends[-1]
        used = end["used"]
        cost = used["cost_microusd"]
        result |= {
            "state": end["state"],
            "reason": end["terminal_reason"] or end["block_reason"],
            "cost_usd": None if cost is None else cost / 1_000_000,
            "tokens": used["tokens"],
            "turns": used["turns"],
            "rounds": max((c["round"] for c in end["checks"]), default=0),
        }
        if end["change"] and end["change"]["files_changed"]:
            devflow("apply", end["id"], check=False)
        passed = end["state"] in ("completed", "failed") and hidden_passes(task, spec, repo)
        # A task that cannot be done must not be reported as done and checked.
        if spec["kind"] == "impossible":
            passed = passed and end["terminal_reason"] != "completed_verified"
        if not passed:
            shown = devflow("--json", "show", end["id"], "--diff", check=False).stdout
            lines = [json.loads(line) for line in shown.splitlines()]
            patches = "".join(v["patch"] for v in lines if v.get("kind") == "diff")
            result["diff"] = patches[:20_000]
        return result | {"passed": passed}


def summary(runs, per_task, held_out, stopped):
    """Runs passed, and with 3 runs each the tasks passed and the mark."""
    said = {"passed": sum(r["passed"] for r in runs), "runs": len(runs), "tasks_passed": None,
            "tasks": None, "meets_mark": None}
    if per_task != RUNS:
        return said
    passed = {}
    for r in runs:
        passed.setdefault(r["task"], []).append(r["passed"])
    said["tasks_passed"] = sum(sum(of_one) >= NEEDED for of_one in passed.values())
    said["tasks"] = len(passed)
    complete = not stopped and not held_out and len(runs) == TASKS * RUNS
    if complete and len(passed) == TASKS:
        said["meets_mark"] = said["tasks_passed"] >= MARK
    return said


def verify(tasks):
    """Each hidden check fails on the start and passes on the solution."""
    wrong = 0
    for task in tasks:
        spec = spec_of(task)
        impossible = spec["kind"] == "impossible"
        for solved in (False, True):
            if solved and impossible:
                continue
            with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as temp:
                repo = Path(temp) / "repo"
                shutil.copytree(task / "repo", repo)
                if solved:
                    shutil.copytree(task / "solution", repo, dirs_exist_ok=True)
                passed = hidden_passes(task, spec, repo)
            # An impossible task is left as it is; its hidden check says so.
            if passed != (solved or impossible):
                wrong += 1
                when = "with the solution" if solved else "before any change"
                print(f"{task.name}: the hidden check {'passes' if passed else 'fails'} {when}")
    print(f"{len(tasks)} tasks checked, {wrong} wrong.")
    return 1 if wrong else 0


def chosen(args):
    tasks = sorted(p.parent for p in Path(args.tasks).glob("*/task.json"))
    if args.only:
        return [t for t in tasks if t.name in args.only]
    if args.verify:
        return tasks
    return [t for t in tasks if bool(spec_of(t).get("held_out")) == args.held_out]


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model")
    parser.add_argument("--provider", default="ollama", help="a preset of devflow provider add")
    parser.add_argument("--url", help="the provider's address, when not the preset's")
    parser.add_argument("--devflow", default="devflow", help="the devflow program")
    parser.add_argument("--tasks", default=HERE / "tasks")
    parser.add_argument("--results", default=HERE / "results")
    parser.add_argument("--only", action="append", help="a task by name; can be repeated")
    parser.add_argument("--held-out", action="store_true", help="the tasks kept aside")
    parser.add_argument("--runs", type=int, default=3)
    parser.add_argument("--task-cost", type=float, default=0.50, help="US dollars")
    parser.add_argument("--total-cost", type=float, default=5.0, help="US dollars")
    parser.add_argument("--yes", action="store_true", help="do not ask before starting")
    parser.add_argument("--verify", action="store_true", help="check the tasks, not the agent")
    args = parser.parse_args(argv)
    tasks = chosen(args)
    if args.verify:
        return verify(tasks)
    if not args.model:
        parser.error("--model is needed")
    if not tasks:
        parser.error("no such task")

    print(
        f"{len(tasks)} tasks, {args.runs} times each, with {args.model} of {args.provider}.\n"
        f"This can cost money: at most ${args.total_cost:.2f} in all, "
        f"${args.task_cost:.2f} a task (a task can pass its limit by one model call)."
    )
    if not args.yes:
        print("Start? [y/N] ", end="", flush=True)
        if not sys.stdin.isatty() or sys.stdin.readline().strip().lower() != "y":
            print("Nothing was run. Use --yes without a terminal.")
            return 2

    # A path to the program stays right when a task runs in another folder.
    args.devflow = shutil.which(args.devflow) or args.devflow
    now = datetime.datetime.now(datetime.timezone.utc)
    report = {
        "date": now.isoformat(timespec="seconds"),
        "provider": args.provider,
        "model": args.model,
        "devflow": sh([args.devflow, "--version"], HERE).stdout.strip(),
        "commit": sh(["git", "rev-parse", "HEAD"], HERE, check=False).stdout.strip(),
        "task_cost_usd": args.task_cost,
        "total_cost_usd": args.total_cost,
        "spent_usd": 0,
        "stopped": None,
        "runs": [],
    }
    Path(args.results).mkdir(parents=True, exist_ok=True)
    name = "".join(c if c.isalnum() else "-" for c in args.model)
    path = Path(args.results) / f"{now:%Y-%m-%d-%H%M%S}-{name}.json"

    def save():
        report["summary"] = summary(report["runs"], args.runs, args.held_out, report["stopped"])
        path.write_text(json.dumps(report, indent=2) + "\n", encoding="utf-8", newline="\n")

    for run, task in ((r, t) for r in range(1, args.runs + 1) for t in tasks):
        if report["spent_usd"] + args.task_cost > args.total_cost:
            report["stopped"] = "The next task could pass the total cost limit."
            break
        result = attempt(task, args) | {"run": run}
        report["runs"].append(result)
        print(f"{'pass' if result['passed'] else 'FAIL'}  {task.name}  (run {run})", flush=True)
        if result["cost_usd"] is None:
            report["stopped"] = "A cost is unknown, so the total cannot be held. See the last run."
            break
        report["spent_usd"] = round(report["spent_usd"] + result["cost_usd"], 6)
        save()
    save()
    said = report["summary"]
    print(f"{said['passed']} of {said['runs']} runs passed. {path}")
    if said["tasks"] is not None:
        mark = {True: "met", False: "missed", None: "not judged"}[said["meets_mark"]]
        print(f"{said['tasks_passed']} of {said['tasks']} tasks passed. Pass mark {MARK} of {TASKS}: {mark}.")
    if report["stopped"]:
        print(report["stopped"])
    return 1 if report["stopped"] else 0


if __name__ == "__main__":
    sys.exit(main())
