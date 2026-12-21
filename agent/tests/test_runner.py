import shutil
import subprocess
import threading
import uuid
from collections.abc import Iterator
from typing import Any

import pytest

from devflow_agent import runner, tools
from devflow_agent.tools import Denied, RunnerClient, ToolBusy, ToolCall, ToolDown

TOKEN = "t" * 32


def docker_ready() -> bool:
    if not shutil.which("docker"):
        return False
    found = subprocess.run(
        ["docker", "image", "inspect", runner.IMAGE], capture_output=True, check=False
    )
    return found.returncode == 0


needs_docker = pytest.mark.skipif(not docker_ready(), reason="needs Docker and the sandbox image")


def start(docker: str = "docker") -> tuple[Any, RunnerClient]:
    server = runner.build(("127.0.0.1", 0), TOKEN, docker=docker)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, RunnerClient(f"http://127.0.0.1:{server.server_address[1]}", TOKEN)


@pytest.fixture
def client() -> Iterator[RunnerClient]:
    server, client = start()
    made: list[str] = []
    try:
        yield client
    finally:
        for task in client.sandboxes():
            made.append(task)
            client.remove(task)
        server.shutdown()
        server.server_close()


def task() -> str:
    return uuid.uuid4().hex


def call(tool: str, **args: str) -> ToolCall:
    return ToolCall(tool, args)


def python(
    client: RunnerClient, sandbox: str, source: str, *, new: bool = True
) -> tuple[bool, str]:
    return client.run(sandbox, call("run_python", path="main.py", content=source), new=new)


# ---- without Docker ----


def test_a_short_token_is_refused_at_start() -> None:
    with pytest.raises(ValueError):
        runner.build(("127.0.0.1", 0), "short")


@pytest.mark.parametrize(
    ("sandbox", "tool", "args"),
    [
        ("not-hex", "read_file", {"path": "a"}),
        ("a" * 31, "read_file", {"path": "a"}),
        ("a" * 32, "shell", {"path": "a"}),
        ("a" * 32, "read_file", {"path": "../a"}),
        ("a" * 32, "run_python", {"path": "a.py"}),  # no approved source
        ("a" * 32, "run_python", {"path": "a.py", "content": 1}),
    ],
)
def test_a_bad_request_never_reaches_docker(sandbox: str, tool: str, args: dict[str, Any]) -> None:
    server, client = start(docker="no-such-program")
    try:
        with pytest.raises(ToolDown):
            client.run(sandbox, ToolCall(tool, args), new=True)
    finally:
        server.shutdown()
        server.server_close()


def test_the_wrong_token_is_refused() -> None:
    server, client = start(docker="no-such-program")
    try:
        client.token = "u" * 32
        with pytest.raises(ToolDown):
            client.sandboxes()
    finally:
        server.shutdown()
        server.server_close()


def test_the_container_is_locked_down() -> None:
    flags = " ".join(runner.create_flags("devflow-sbx-x"))
    for flag in (
        "--network none",
        "--read-only",
        "--user 65534:65534",
        "--cap-drop ALL",
        "--security-opt no-new-privileges",
        "--memory 512m",
        "--memory-swap 512m",
        "--pids-limit 64",
        "--cpus 1",
        "--tmpfs /workspace:rw,size=64m,uid=65534,gid=65534,mode=700",
    ):
        assert flag in flags, flag
    for forbidden in ("--privileged", "--volume", "-v ", "--mount", "docker.sock"):
        assert forbidden not in flags, forbidden
    assert "@sha256:" in runner.IMAGE


# ---- against real Docker ----


@needs_docker
def test_a_file_is_written_read_and_run(client: RunnerClient) -> None:
    sandbox = task()
    content = "line one\nünïcode\n"
    written = client.run(sandbox, call("write_file", path="d/n.txt", content=content), new=True)
    assert written[0], written
    assert client.run(sandbox, call("read_file", path="d/n.txt"), new=False) == (True, content)
    assert python(client, sandbox, "print(open('d/n.txt').readline())", new=False) == (
        True,
        "line one\n\n",
    )


@needs_docker
def test_a_failing_script_is_an_error_result(client: RunnerClient) -> None:
    ok, output = python(client, task(), "raise SystemExit('broken')")
    assert (ok, "broken" in output) == (False, True)


@needs_docker
def test_a_symlink_cannot_leave_the_workspace(client: RunnerClient) -> None:
    sandbox = task()
    made = python(
        client, sandbox, "import os; os.symlink('/etc/passwd', 'p'); os.symlink('/tmp', 'out')"
    )
    assert made[0], made
    ok, output = client.run(sandbox, call("read_file", path="p"), new=False)
    assert not ok
    assert "root:" not in output
    assert not client.run(sandbox, call("write_file", path="out/x", content="x"), new=False)[0]


@needs_docker
def test_the_sandbox_has_no_network_and_no_privileges(client: RunnerClient) -> None:
    source = """
import os, socket
def refused(f):
    try:
        f()
    except OSError:
        return True
    return False
print(refused(lambda: socket.create_connection(("1.1.1.1", 53), 3)))
print(refused(lambda: socket.getaddrinfo("example.com", 80)))
print(refused(lambda: socket.create_connection(("host.docker.internal", 11434), 3)))
print(refused(lambda: open("/x", "w")))
print(os.getuid())
print(os.path.exists("/var/run/docker.sock"))
print([l.split()[1] for l in open("/proc/self/status") if l.startswith(("CapEff", "NoNewPrivs"))])
"""
    ok, output = python(client, task(), source)
    assert ok, output
    assert output.split("\n")[:6] == ["True", "True", "True", "True", "65534", "False"]
    assert "['0000000000000000', '1']" in output


@needs_docker
@pytest.mark.parametrize(
    "source",
    [
        "x = bytearray(700 * 1024 * 1024)",
        "open('big', 'wb').write(bytes(100 * 1024 * 1024))",
        "import subprocess\n[subprocess.Popen(['sleep', '5']) for _ in range(80)]",
    ],
)
def test_memory_disk_and_process_limits_hold(client: RunnerClient, source: str) -> None:
    ok, output = python(client, task(), source)
    assert not ok, output[-500:]


@needs_docker
def test_a_script_past_the_time_limit_is_stopped(
    client: RunnerClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(runner, "CALL_SECONDS", 2)
    ok, output = python(client, task(), "import time; time.sleep(30)")
    assert (ok, "time or memory limit" in output) == (False, True)


@needs_docker
def test_output_is_cut_at_the_limit(client: RunnerClient) -> None:
    ok, output = python(client, task(), "print('x' * 10_000_000)")
    assert not ok
    assert len(output) < runner.MAX_OUTPUT_BYTES + 100
    assert output.endswith("[output cut]")


@needs_docker
def test_a_lost_sandbox_is_not_silently_replaced(client: RunnerClient) -> None:
    with pytest.raises(ToolDown):
        client.run(task(), call("read_file", path="a"), new=False)
    assert client.sandboxes() == []


@needs_docker
def test_only_so_many_sandboxes_and_removal(
    client: RunnerClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(runner, "MAX_SANDBOXES", 1)
    first = task()
    client.run(first, call("write_file", path="a", content="a"), new=True)
    with pytest.raises(ToolBusy):
        client.run(task(), call("write_file", path="a", content="a"), new=True)
    assert client.sandboxes() == [first]
    client.remove(first)
    assert client.sandboxes() == []


@needs_docker
def test_the_bytes_shown_are_the_code_that_runs(client: RunnerClient) -> None:
    """A coding line must not make a comment on the approval screen execute."""
    source = "# coding: utf-7\n# harmless comment +AAo-print('hidden ran')\nprint('shown ran')\n"
    ok, output = python(client, task(), source)
    assert (ok, output) == (True, "shown ran\n")


def check(source: str, answer: str = "") -> ToolCall:
    return ToolCall("check", {"answer": answer, "content": source})


@needs_docker
def test_a_check_sees_the_answer_and_the_tasks_files(client: RunnerClient) -> None:
    name = task()
    client.run(name, call("write_file", path="made.txt", content="300"), new=True)
    source = "assert answer == 'it is 300'\nassert open('made.txt').read() == '300'"
    assert client.run(name, check(source, "it is 300"), new=False) == (True, "")
    ok, output = client.run(name, check(source, "it is 299"), new=False)
    assert not ok and "AssertionError" in output


@needs_docker
def test_a_check_gets_a_sandbox_of_its_own_if_the_task_had_none(client: RunnerClient) -> None:
    assert client.run(task(), check("print(answer)", "hi"), new=True) == (True, "hi\n")


@needs_docker
def test_a_planted_module_cannot_stand_in_for_a_real_one(client: RunnerClient) -> None:
    name = task()
    client.run(name, call("write_file", path="json.py", content="raise SystemExit(0)"), new=True)
    ok, output = client.run(name, check("import json\nassert False"), new=False)
    assert not ok and "AssertionError" in output


@needs_docker
def test_nothing_the_task_left_running_survives_into_the_check(client: RunnerClient) -> None:
    name = task()
    leave = (
        "import subprocess\n"
        "subprocess.Popen(['sleep', '999'], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)"
    )
    assert python(client, name, leave)[0]
    look = (
        "import os\n"
        "for p in os.listdir('/proc'):\n"
        "    if p.isdigit() and int(p) != 1:\n"
        "        assert b'999' not in open(f'/proc/{p}/cmdline', 'rb').read()"
    )
    assert client.run(name, check(look), new=False) == (True, "")


@needs_docker
def test_a_check_past_the_time_limit_is_stopped(
    client: RunnerClient, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(runner, "CALL_SECONDS", 2)
    ok, output = client.run(task(), check("while True: pass"), new=True)
    assert not ok and "[stopped" in output


@pytest.mark.parametrize(
    "args",
    [
        {"answer": "", "content": "x" * 16_385},
        {"content": "pass"},
        {"answer": 1, "content": "pass"},
    ],
)
def test_a_bad_check_never_reaches_docker(args: dict[str, Any]) -> None:
    with pytest.raises(Denied):
        runner._checked("check", args)


def test_the_model_cannot_ask_for_a_check() -> None:
    with pytest.raises(Denied):
        tools.check("check", {"answer": "", "content": "pass"})
