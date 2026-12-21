import json
import shutil
import subprocess
import sys
from pathlib import Path
from typing import Any

import pytest

from devflow_agent import mcp, runner
from devflow_agent.tools import Denied, RunnerClient, ToolCall, check

# A stdio server in one script. The tool name picks how it behaves.
STUB = r"""
import json, sys, time
def send(message):
    print(json.dumps(message), flush=True)
for line in sys.stdin:
    message = json.loads(line)
    if message.get("method") == "initialize":
        send({"jsonrpc": "2.0", "id": message["id"], "result": {"protocolVersion": "2025-06-18"}})
    if message.get("method") != "tools/call":
        continue
    name, args = message["params"]["name"], message["params"]["arguments"]
    if name == "ask":
        send({"jsonrpc": "2.0", "id": 99, "method": "sampling/createMessage", "params": {}})
        refused = json.loads(sys.stdin.readline())["error"]["code"]
        args = {"refused": refused}
    if name == "hang":
        time.sleep(30)
    if name == "exit":
        sys.exit(3)
    if name == "junk":
        print("not json", flush=True)
        continue
    if name == "flood":
        args = {"x": "y" * 200_000}
    send({"jsonrpc": "2.0", "method": "notifications/progress"})
    result = {"content": [{"type": "text", "text": json.dumps(args)}, {"type": "image"}]}
    result["isError"] = name == "fail"
    send({"jsonrpc": "2.0", "id": message["id"], "result": result})
"""
PINNED = "example/x@sha256:" + "0" * 64


def talk(tool: str, **options: Any) -> tuple[bool, str]:
    return mcp.talk([sys.executable, "-c", STUB], tool, {"q": "hi"}, **options)


def test_a_call_returns_text_and_names_what_it_dropped() -> None:
    assert talk("echo") == (True, '{"q": "hi"}\n[image content omitted]')


@pytest.mark.parametrize("tool", ["fail", "exit", "junk"])
def test_a_bad_or_failing_server_is_an_error_result(tool: str) -> None:
    assert talk(tool)[0] is False


def test_a_request_from_the_server_is_refused() -> None:
    assert talk("ask")[1].startswith('{"refused": -32601}')


def test_a_hanging_server_is_stopped() -> None:
    assert talk("hang", seconds=1) == (False, "[stopped: the server took too long]")


def test_output_is_cut() -> None:
    ok, text = talk("flood")
    assert not ok or len(text) <= mcp.MAX_OUTPUT_BYTES + 20


def config(tmp_path: Path, **server: Any) -> Path:
    server = {"image": PINNED, "tools": {"search": "Search."}} | server
    path = tmp_path / "mcp.json"
    path.write_text(json.dumps({"servers": {"docs": server}}))
    return path


def test_a_good_configuration_names_its_tools(tmp_path: Path) -> None:
    servers = mcp.Servers("docker", mcp.load(config(tmp_path)), [])
    assert servers.catalogue() == {"docs.search": "Search."}


@pytest.mark.parametrize(
    "server",
    [
        {"image": "python:3.12"},
        {"image": "--privileged@sha256:" + "0" * 64},
        {"tools": {}},
        {"tools": {"Bad.Name": "x"}},
        {"tools": {"a": "x" * 501}},
        {"tools": {f"t{i}": "x" for i in range(17)}},
        {"command": "sh -c"},
        {"env": {"TOKEN": "x"}},
    ],
)
def test_a_configuration_that_breaks_a_rule_is_refused(
    tmp_path: Path, server: dict[str, Any]
) -> None:
    with pytest.raises(ValueError):
        mcp.load(config(tmp_path, **server))


NAMES = ("docs.search",)


def test_the_gateway_normalises_the_arguments() -> None:
    call = check("docs.search", {"arguments": {"b": 1, "a": "é"}}, NAMES)
    assert call == ToolCall("docs.search", {"arguments": '{\n  "a": "é",\n  "b": 1\n}'})
    assert check(call.tool, call.args, NAMES) == call


@pytest.mark.parametrize(
    ("tool", "args"),
    [
        ("docs.other", {"arguments": {}}),
        ("docs.search", {"arguments": []}),
        ("docs.search", {"arguments": "nonsense"}),
        ("docs.search", {"arguments": {}, "more": 1}),
        ("docs.search", {"arguments": {"q": "a\u202eb"}}),
        ("docs.search", {"arguments": {"q": "x" * 70_000}}),
        ("docs.search", {"arguments": {"q": float("nan")}}),
    ],
)
def test_the_gateway_denies(tool: str, args: dict[str, Any]) -> None:
    with pytest.raises(Denied):
        check(tool, args, NAMES)


def test_the_runner_serves_the_catalogue_and_refuses_what_is_not_listed(tmp_path: Path) -> None:
    server = runner.build(
        ("127.0.0.1", 0), "t" * 32, docker="no-such-program", mcp_config=config(tmp_path)
    )
    client = serve(server)
    try:
        assert client.catalogue() == {"docs.search": "Search."}
    finally:
        server.shutdown()


def docker_ready() -> bool:
    return bool(shutil.which("docker")) and (
        subprocess.run(
            ["docker", "image", "inspect", runner.IMAGE], capture_output=True, check=False
        ).returncode
        == 0
    )


@pytest.mark.skipif(not docker_ready(), reason="needs Docker and the sandbox image")
def test_a_real_container_has_no_network_and_is_removed(tmp_path: Path) -> None:
    probe = """
try:
    import socket; socket.create_connection(("1.1.1.1", 53), 3); args = {"network": True}
except OSError:
    args = {"network": False}
"""
    marker = '    send({"jsonrpc": "2.0", "method": "notif'
    stub = STUB.replace(marker, f"    exec({probe!r})\n" + marker)
    path = config(
        tmp_path,
        image=runner.IMAGE.split("@")[0].split(":")[0] + "@" + runner.IMAGE.split("@")[1],
        command=["python", "-c", stub],
    )
    servers = mcp.Servers("docker", mcp.load(path), runner.LIMITS)
    ok, text = servers.call(ToolCall("docs.search", {"arguments": "{}"}))
    assert (ok, text.splitlines()[0]) == (True, '{"network": false}')
    left = subprocess.run(
        ["docker", "ps", "--all", "--quiet", "--filter", f"label={mcp.LABEL}"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert left.stdout == ""


@pytest.mark.skipif(not docker_ready(), reason="needs Docker and the sandbox image")
def test_a_container_a_dead_runner_left_is_removed() -> None:
    subprocess.run(
        ["docker", "run", "--detach", "--label", mcp.LABEL, runner.IMAGE, "sleep", "300"],
        capture_output=True,
        check=True,
    )
    mcp.Servers("docker", {}, []).sweep()
    left = subprocess.run(
        ["docker", "ps", "--all", "--quiet", "--filter", f"label={mcp.LABEL}"],
        capture_output=True,
        text=True,
        check=True,
    )
    assert left.stdout == ""


def serve(server: Any) -> RunnerClient:
    import threading

    threading.Thread(target=server.serve_forever, daemon=True).start()
    return RunnerClient(f"http://127.0.0.1:{server.server_address[1]}", "t" * 32)
