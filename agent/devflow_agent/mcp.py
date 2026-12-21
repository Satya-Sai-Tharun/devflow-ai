"""MCP servers the operator listed (ADR 0009): their configuration and one call to one of them.

Only the runner uses this. Each call starts its own locked-down container. A server is never asked
what it offers: the operator names and describes each tool, so nothing a server writes can reach
the model as instructions, and whatever it answers is data.
"""

import json
import re
import secrets
import subprocess
import threading
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import IO, Any

from devflow_agent.tools import ToolCall

PREFIX = "devflow-mcp-"
LABEL = "devflow.mcp"
CALL_SECONDS = 60
MAX_OUTPUT_BYTES = 65_536
MAX_READ_BYTES = 1_000_000  # everything a server may say during one call
MAX_AT_ONCE = 4
MAX_TOOLS = 16
MAX_DESCRIPTION_CHARS = 500
PROTOCOL = "2025-06-18"

_NAME = re.compile(r"[a-z0-9_-]{1,32}")
# A digest, so that what runs cannot change under the name; no leading "-" for Docker to read.
_IMAGE = re.compile(r"([a-z0-9][a-zA-Z0-9._/:-]*@)?sha256:[0-9a-f]{64}")


class Busy(Exception):
    pass


@dataclass(frozen=True)
class Server:
    image: str
    command: list[str]
    tools: dict[str, str]


def load(path: Path) -> dict[str, Server]:
    """The configured servers. ValueError for a file that breaks a rule."""
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as error:
        raise ValueError(f"cannot read the MCP configuration ({type(error).__name__})") from None
    if (
        not isinstance(data, dict)
        or set(data) != {"servers"}
        or not isinstance(data["servers"], dict)
    ):
        raise ValueError('the MCP configuration is {"servers": {...}}')
    servers = {}
    for name, entry in data["servers"].items():
        if not _NAME.fullmatch(name):
            raise ValueError("a server name is 1 to 32 of a-z, 0-9, _ and -")
        if not isinstance(entry, dict) or set(entry) - {"image", "command", "tools"}:
            raise ValueError(f"{name}: only image, command and tools")
        image, command = entry.get("image"), entry.get("command", [])
        tools = entry.get("tools")
        if not isinstance(image, str) or not _IMAGE.fullmatch(image):
            raise ValueError(f"{name}: the image must be pinned by sha256 digest")
        if not isinstance(command, list) or not all(isinstance(part, str) for part in command):
            raise ValueError(f"{name}: command is a list of text")
        if not isinstance(tools, dict) or not tools:
            raise ValueError(f"{name}: list at least one tool")
        for tool, description in tools.items():
            if not _NAME.fullmatch(tool):
                raise ValueError(f"{name}: a tool name is 1 to 32 of a-z, 0-9, _ and -")
            if not isinstance(description, str) or len(description) > MAX_DESCRIPTION_CHARS:
                raise ValueError(f"{name}.{tool}: a description is at most 500 characters")
        servers[name] = Server(image, command, tools)
    if sum(len(server.tools) for server in servers.values()) > MAX_TOOLS:
        raise ValueError(f"at most {MAX_TOOLS} MCP tools")
    return servers


def _send(pipe: IO[bytes], message: dict[str, Any]) -> None:
    pipe.write(json.dumps({"jsonrpc": "2.0", **message}).encode() + b"\n")
    pipe.flush()


def _exchange(process: subprocess.Popen[bytes], tool: str, arguments: Any) -> dict[str, Any]:
    """The reply to tools/call. ValueError when the server does not give one."""
    assert process.stdin is not None and process.stdout is not None
    left = MAX_READ_BYTES

    def reply(number: int) -> dict[str, Any]:
        nonlocal left
        assert process.stdin is not None and process.stdout is not None
        while True:
            line = process.stdout.readline(left + 1)
            left -= len(line)
            if not line or left < 0:
                raise ValueError("no reply")
            message = json.loads(line)
            if not isinstance(message, dict):
                raise ValueError("not a message")  # noqa: TRY004 - one failure
            if "method" in message:
                if "id" in message:  # the server asks for something: there is nothing to give
                    error = {"code": -32601, "message": "method not found"}
                    _send(process.stdin, {"id": message["id"], "error": error})
            elif message.get("id") == number:
                return message

    client = {"name": "devflow", "version": "0"}
    hello = {"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": client}
    _send(process.stdin, {"id": 1, "method": "initialize", "params": hello})
    if "result" not in reply(1):
        raise ValueError("initialize refused")
    _send(process.stdin, {"method": "notifications/initialized"})
    params = {"name": tool, "arguments": arguments}
    _send(process.stdin, {"id": 2, "method": "tools/call", "params": params})
    return reply(2)


def _text(message: dict[str, Any]) -> tuple[bool, str]:
    result = message.get("result")
    if not isinstance(result, dict):
        error = message.get("error")
        said = error.get("message") if isinstance(error, dict) else None
        return False, str(said or "the server refused the call")
    content = result.get("content")
    parts = []
    for item in content if isinstance(content, list) else []:
        kind = item.get("type") if isinstance(item, dict) else None
        if kind == "text":
            parts.append(str(item.get("text", "")))
        else:
            parts.append(f"[{str(kind)[:32]} content omitted]")
    return result.get("isError") is not True, "\n".join(parts)


def talk(
    command: list[str],
    tool: str,
    arguments: Any,
    *,
    seconds: float = CALL_SECONDS,
    stop: Callable[[], None] = lambda: None,
) -> tuple[bool, str]:
    """One call to the stdio server that `command` starts. `stop` removes what outlives it."""
    late = threading.Event()
    with subprocess.Popen(
        command, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
    ) as process:

        def give_up() -> None:
            late.set()
            stop()
            process.kill()

        watchdog = threading.Timer(seconds, give_up)
        watchdog.start()
        try:
            ok, text = _text(_exchange(process, tool, arguments))
        except (OSError, ValueError, RecursionError):
            if late.is_set():
                return False, "[stopped: the server took too long]"
            try:
                code = process.wait(timeout=5)
            except subprocess.TimeoutExpired:
                code = None
            if code == 125:  # Docker's own failure, such as a missing image: not the server's
                raise subprocess.SubprocessError("docker run failed") from None
            return False, "the server did not answer the call"
        finally:
            watchdog.cancel()
            stop()
            process.kill()
    data = text.encode("utf-8", "replace")
    if len(data) > MAX_OUTPUT_BYTES:
        return False, data[:MAX_OUTPUT_BYTES].decode("utf-8", "ignore") + "\n[output cut]"
    return ok, text


class Servers:
    def __init__(self, docker: str, servers: dict[str, Server], limits: list[str]) -> None:
        self.docker = docker
        self.servers = servers
        self.limits = limits
        self.slots = threading.BoundedSemaphore(MAX_AT_ONCE)

    def sweep(self) -> None:
        """Removes containers a runner that died left behind: nothing else bounds their life."""
        found = subprocess.run(
            [self.docker, "ps", "--all", "--quiet", "--filter", f"label={LABEL}"],
            capture_output=True, text=True, timeout=30, check=True,
        )  # fmt: skip
        if ids := found.stdout.split():
            subprocess.run(
                [self.docker, "rm", "--force", *ids], capture_output=True, timeout=60, check=True
            )

    def catalogue(self) -> dict[str, str]:
        return {
            f"{name}.{tool}": description
            for name, server in self.servers.items()
            for tool, description in server.tools.items()
        }

    def call(self, call: ToolCall) -> tuple[bool, str]:
        """`call` has passed the gateway check against `catalogue()`."""
        name, tool = call.tool.split(".", 1)
        server = self.servers[name]
        container = PREFIX + secrets.token_hex(8)
        command = [
            self.docker, "run", "--interactive", "--rm", "--pull", "never",
            "--name", container, "--label", LABEL, *self.limits, server.image, *server.command,
        ]  # fmt: skip

        def remove() -> None:
            # Killing the Docker client leaves the container running.
            subprocess.run(
                [self.docker, "rm", "--force", container],
                capture_output=True,
                timeout=30,
                check=False,
            )

        if not self.slots.acquire(timeout=30):
            raise Busy
        try:
            return talk(command, tool, json.loads(call.args["arguments"]), stop=remove)
        finally:
            self.slots.release()
