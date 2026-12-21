"""The sandbox runner (ADR 0009): the only DevFlow process that calls Docker.

Run with `python -m devflow_agent.runner`. It listens on loopback, needs DEVFLOW_RUNNER_TOKEN and
builds every Docker flag itself; a request chooses only a task, one of three tools and its
arguments, which are checked again here.
"""

import hmac
import json
import logging
import os
import re
import subprocess
import tempfile
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from typing import Any

from devflow_agent import mcp
from devflow_agent.tools import (
    CHECK,
    MAX_CHECK_BYTES,
    MAX_CONTENT_BYTES,
    MIN_TOKEN_CHARS,
    Denied,
    ToolCall,
    check,
)

LOGGER = logging.getLogger(__name__)

IMAGE = (
    "python:3.12-slim-bookworm"
    "@sha256:44cf1793efa7c7a476bb0f2cff81443f4a072c90c1cb127e2924933daa3e8c64"
)
PREFIX = "devflow-sbx-"
LABEL = "devflow.sandbox"
MAX_SANDBOXES = 8
LIFETIME_SECONDS = 25 * 3600  # past the 24 h an approval may wait
CALL_SECONDS = 60
MAX_OUTPUT_BYTES = 65_536
MAX_BODY_BYTES = 500_000

# Runs inside the sandbox. The path is checked again after links are resolved.
FILES = """
import os, sys
root = "/workspace"
path = os.path.realpath(os.path.join(root, sys.argv[2]))
if not path.startswith(root + "/"):
    sys.exit("the path leaves the workspace")
try:
    if sys.argv[1] == "read":
        with open(path, "rb") as f:
            sys.stdout.buffer.write(f.read(65536))
    else:
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "wb") as f:
            f.write(sys.stdin.buffer.read())
        print("written")
except OSError as error:
    sys.exit(error.strerror)
"""


# Compiles the approved text itself: fed to `python -`, a coding line in the source would decode
# the same bytes into other code.
RUN = """
import sys
source = sys.stdin.buffer.read().decode("utf-8")
exec(compile(source, "script", "exec"), {"__name__": "__main__"})
"""


# The submitter's check. Whatever the task left running is stopped first, so it cannot answer
# for the check; `-I` keeps the files the task wrote from standing in for standard modules.
CHECKED = """
import json, os, sys
keep = {1, os.getpid(), os.getppid()}
for entry in os.listdir("/proc"):
    if entry.isdigit() and int(entry) not in keep:
        try:
            os.kill(int(entry), 9)
        except OSError:
            pass
given = json.loads(sys.stdin.buffer.read())
names = {"__name__": "__main__", "answer": given["answer"]}
exec(compile(given["content"], "check", "exec"), names)
"""


class Gone(Exception):
    pass


class Full(Exception):
    pass


# What every container the runner starts is held to, MCP servers included.
LIMITS = [
        "--network", "none",
        "--read-only",
        "--user", "65534:65534",
        "--cap-drop", "ALL",
        "--security-opt", "no-new-privileges",
        "--memory", "512m",
        "--memory-swap", "512m",
        "--pids-limit", "64",
        "--cpus", "1",
        "--tmpfs", "/tmp:rw,size=16m",
        "--env", "HOME=/tmp",
]  # fmt: skip


def create_flags(name: str) -> list[str]:
    return [
        "--detach",
        "--rm",
        "--name", name,
        "--label", LABEL,
        *LIMITS,
        "--tmpfs", "/workspace:rw,size=64m,uid=65534,gid=65534,mode=700",
        "--workdir", "/workspace",
    ]  # fmt: skip


class Sandboxes:
    def __init__(self, docker: str) -> None:
        self.docker = docker
        self.lock = threading.Lock()

    def _docker(self, *args: str) -> subprocess.CompletedProcess[str]:
        return subprocess.run(
            [self.docker, *args], capture_output=True, text=True, timeout=60, check=False
        )

    def list(self) -> list[str]:
        found = self._docker("ps", "--filter", f"label={LABEL}", "--format", "{{.Names}}")
        found.check_returncode()
        return [name.removeprefix(PREFIX) for name in found.stdout.split()]

    def ensure(self, task: str, new: bool) -> None:
        with self.lock:
            running = self.list()
            if task in running:
                return
            if not new:
                raise Gone
            if len(running) >= MAX_SANDBOXES:
                raise Full
            flags = create_flags(PREFIX + task)
            self._docker("run", *flags, IMAGE, "sleep", str(LIFETIME_SECONDS)).check_returncode()

    def remove(self, task: str) -> None:
        self._docker("rm", "--force", PREFIX + task)

    def call(self, task: str, call: ToolCall) -> tuple[bool, str]:
        inside = ["timeout", "--signal=KILL", str(CALL_SECONDS), "python"]
        path = call.args.get("path", "")
        given_text = call.args.get("content", "")
        if call.tool == CHECK:
            inside += ["-I", "-c", CHECKED]
            given_text = json.dumps(call.args)
        elif call.tool == "read_file":
            inside += ["-I", "-c", FILES, "read", path]
        elif call.tool == "write_file":
            inside += ["-I", "-c", FILES, "write", path]
        else:
            inside += ["-c", RUN]  # the approved source, not whatever the file holds now
        command = [self.docker, "exec", "--interactive", PREFIX + task, *inside]
        with tempfile.TemporaryFile() as given:
            given.write(given_text.encode("utf-8", "replace"))
            given.seek(0)
            with subprocess.Popen(
                command, stdin=given, stdout=subprocess.PIPE, stderr=subprocess.STDOUT
            ) as process:
                watchdog = threading.Timer(CALL_SECONDS + 15, process.kill)
                watchdog.start()
                try:
                    assert process.stdout is not None
                    output = process.stdout.read(MAX_OUTPUT_BYTES + 1)
                    cut = len(output) > MAX_OUTPUT_BYTES
                    if cut:
                        process.kill()  # what runs inside stops at its own time limit
                    code = process.wait()
                finally:
                    watchdog.cancel()
        text = output[:MAX_OUTPUT_BYTES].decode("utf-8", "replace")
        if cut:
            return False, text + "\n[output cut]"
        if code == 137:
            return False, text + "\n[stopped: time or memory limit]"
        return code == 0, text


def _checked(tool: object, args: object) -> ToolCall:
    """As the gateway checks it, plus the approved source that run_python carries here."""
    if tool == CHECK:
        if (
            not isinstance(args, dict)
            or set(args) != {"answer", "content"}
            or not all(isinstance(value, str) for value in args.values())
            or len(args["content"].encode("utf-8", "replace")) > MAX_CHECK_BYTES
        ):
            raise Denied("a check is its source and the answer")
        return ToolCall(CHECK, args)
    if tool == "run_python":
        if not isinstance(args, dict) or not isinstance(args.get("content"), str):
            raise Denied("run_python needs the approved source")
        if len(args["content"].encode("utf-8", "replace")) > MAX_CONTENT_BYTES:
            raise Denied("source is over 64 KiB")
        call = check(tool, {k: v for k, v in args.items() if k != "content"})
        return ToolCall(call.tool, {**call.args, "content": args["content"]})
    return check(tool, args)


class Handler(BaseHTTPRequestHandler):
    server: Any
    timeout = 30  # a client that stops sending does not hold a thread

    def log_message(self, format: str, *args: Any) -> None:
        pass  # request lines carry nothing worth keeping

    def reply(self, status: int, body: Any = None) -> None:
        data = json.dumps(body or {}).encode()
        self.send_response(status)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def handle_request(self) -> None:
        given = (self.headers["Authorization"] or "").encode("latin-1", "replace")
        if not hmac.compare_digest(given, f"Bearer {self.server.token}".encode()):
            return self.reply(401)
        sandboxes: Sandboxes = self.server.sandboxes
        try:
            servers: mcp.Servers = self.server.mcp
            if self.command == "GET" and self.path == "/v1/tools":
                return self.reply(200, {"tools": servers.catalogue()})
            if self.command == "GET" and self.path == "/v1/sandboxes":
                return self.reply(200, {"sandboxes": sandboxes.list()})
            gone = re.fullmatch(r"/v1/sandboxes/([0-9a-f]{32})", self.path)
            if self.command == "DELETE" and gone:
                sandboxes.remove(gone[1])
                return self.reply(200)
            if self.command != "POST" or self.path != "/v1/call":
                return self.reply(404)
            length = int(self.headers["Content-Length"] or 0)
            if not 0 < length <= MAX_BODY_BYTES:
                return self.reply(413)
            body = json.loads(self.rfile.read(length))
            task = body["task"]
            if not isinstance(task, str) or not re.fullmatch(r"[0-9a-f]{32}", task):
                return self.reply(400)
            if body["tool"] in servers.catalogue():
                call = check(body["tool"], body["args"], servers.catalogue())
                ok, output = servers.call(call)
                LOGGER.info("task_%s %s %s", task, call.tool, "ok" if ok else "error")
                return self.reply(200, {"ok": ok, "output": output})
            call = _checked(body["tool"], body["args"])
            sandboxes.ensure(task, body.get("new") is True)
            ok, output = sandboxes.call(task, call)
            LOGGER.info("task_%s %s %s", task, call.tool, "ok" if ok else "error")
            return self.reply(200, {"ok": ok, "output": output})
        except (Denied, ValueError, KeyError, TypeError):
            return self.reply(400)
        except Gone:
            return self.reply(410)
        except (Full, mcp.Busy):
            return self.reply(429)
        except (OSError, subprocess.SubprocessError) as error:
            LOGGER.warning("docker failed (%s)", type(error).__name__)
            return self.reply(503)

    do_GET = do_POST = do_DELETE = handle_request


def build(
    address: tuple[str, int],
    token: str,
    *,
    docker: str = "docker",
    mcp_config: Path | None = None,
) -> ThreadingHTTPServer:
    if len(token) < MIN_TOKEN_CHARS:
        raise ValueError("DEVFLOW_RUNNER_TOKEN must be at least 32 characters")
    configured = mcp.load(mcp_config) if mcp_config else {}
    server: Any = ThreadingHTTPServer(address, Handler)
    server.token = token
    server.sandboxes = Sandboxes(docker)
    server.mcp = mcp.Servers(docker, configured, LIMITS)
    return server


def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(levelname)s %(message)s")
    port = int(os.environ.get("DEVFLOW_RUNNER_PORT") or 8799)
    config = os.environ.get("DEVFLOW_MCP_CONFIG")
    try:
        server = build(
            ("127.0.0.1", port),
            os.environ.get("DEVFLOW_RUNNER_TOKEN", ""),
            mcp_config=Path(config) if config else None,
        )
    except ValueError as error:
        raise SystemExit(str(error)) from None
    try:
        server.mcp.sweep()  # type: ignore[attr-defined]
    except (OSError, subprocess.SubprocessError) as error:
        LOGGER.warning("could not look for old MCP containers (%s)", type(error).__name__)
    LOGGER.info("sandbox runner on 127.0.0.1:%s", port)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
