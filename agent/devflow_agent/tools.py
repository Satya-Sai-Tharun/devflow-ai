"""The tool gateway (ADR 0009): what a tool call may be, and the client of the runner.

The model only asks. A tool that is not listed here does not exist, and nothing in a call or in a
tool's output can change what is allowed. The worker never touches Docker: the runner does.
"""

import hashlib
import http.client
import json
import re
import unicodedata
import urllib.error
import urllib.request
from collections.abc import Collection
from dataclasses import dataclass
from typing import Any
from urllib.parse import urlsplit

from devflow_agent.graph import ModelError

# Arguments of each tool, and whether a person must approve the call.
TOOLS = {
    "read_file": (("path",), False),
    "write_file": (("path", "content"), True),
    "run_python": (("path",), True),
}
# Reads the workspace's uploaded files. It runs in the worker, not the runner, so it is not in TOOLS.
SEARCH = "search_files"
MAX_QUERY_CHARS = 200
# The submitter's check (SR-20). Not in TOOLS: the model cannot ask for it.
CHECK = "check"
MAX_CHECK_BYTES = 16_384
MAX_CONTENT_BYTES = 65_536
MAX_PATH_CHARS = 200
MAX_OUTPUT_CHARS = 65_536
MIN_TOKEN_CHARS = 32
LOCAL_HOSTS = ("127.0.0.1", "localhost", "::1", "host.docker.internal")


# Python's own pattern for a coding line (PEP 263), which it looks for in the first two lines.
_CODING = re.compile(r"^[ \t\f]*#.*?coding[:=][ \t]*([-_.a-zA-Z0-9]+)")


# Printable by category, yet drawn as nothing: fillers, variation selectors and the like.
_BLANK = re.compile(
    "[\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u3164\ufe00-\ufe0f\uffa0\U000e0100-\U000e01ef]"
)


def shows_as_is(text: str) -> bool:
    """No character an approval screen drops, reorders or renders as nothing."""
    if _BLANK.search(text):
        return False
    return all(c.isprintable() or c in "\n\t" or unicodedata.category(c) == "Zs" for c in text)


class Denied(Exception):
    """A call outside the rules; the message is safe to show the model."""


class ToolDown(ModelError):
    def __init__(self) -> None:
        super().__init__("retries_exhausted")


class ToolBusy(Exception):
    """The runner has no room now. Not a failure: the worker tries the job again later."""


@dataclass(frozen=True)
class ToolCall:
    tool: str
    args: dict[str, str]


def _check_mcp(tool: str, args: object) -> ToolCall:
    """An MCP call: one JSON object, written out the way the approver will read it."""
    if not isinstance(args, dict) or set(args) != {"arguments"}:
        raise Denied(f"{tool} takes exactly: arguments")
    given = args["arguments"]
    try:
        if isinstance(given, str):
            given = json.loads(given)
        if not isinstance(given, dict):
            raise Denied("arguments is a JSON object")
        text = json.dumps(given, indent=2, sort_keys=True, ensure_ascii=False, allow_nan=False)
    except (ValueError, TypeError, RecursionError):
        raise Denied("arguments is a JSON object") from None
    if not shows_as_is(text):
        raise Denied("arguments hold hidden characters")
    if len(text.encode()) > MAX_CONTENT_BYTES:
        raise Denied("arguments are over 64 KiB")
    return ToolCall(tool, {"arguments": text})


def _check_search(args: object) -> ToolCall:
    query = args.get("query") if isinstance(args, dict) and set(args) == {"query"} else None
    if not isinstance(query, str) or not 0 < len(query) <= MAX_QUERY_CHARS:
        raise Denied(f"{SEARCH} takes a query of 1 to {MAX_QUERY_CHARS} characters")
    if not query.isprintable():
        raise Denied("query holds hidden characters")
    return ToolCall(SEARCH, {"query": query})


def check(
    tool: object, args: object, mcp: Collection[str] = (), *, search: bool = False
) -> ToolCall:
    """The call, if it is exactly one of the listed tools with exactly its arguments.

    `mcp` names the MCP tools the runner is configured with, each `server.tool`; `search` says
    the task's workspace has files to search.
    """
    if search and tool == SEARCH:
        return _check_search(args)
    if isinstance(tool, str) and tool in mcp and "." in tool:
        return _check_mcp(tool, args)
    if not isinstance(tool, str) or tool not in TOOLS:
        raise Denied("no such tool")
    names = TOOLS[tool][0]
    if not isinstance(args, dict) or set(args) != set(names):
        raise Denied(f"{tool} takes exactly: {', '.join(names)}")
    if not all(isinstance(value, str) for value in args.values()):
        raise Denied("arguments are text")
    path = args["path"]
    if (
        not 0 < len(path) <= MAX_PATH_CHARS
        or not path.isprintable()
        or path.startswith(("/", "-"))
        or "\\" in path
        or ":" in path
        or ".." in path.split("/")
    ):
        raise Denied("path must be a short relative path inside the workspace")
    if tool == "run_python" and not path.endswith(".py"):
        raise Denied("run_python takes a .py file")
    content = args.get("content", "")
    if len(content.encode("utf-8", "replace")) > MAX_CONTENT_BYTES:
        raise Denied("content is over 64 KiB")
    if not shows_as_is(content):
        raise Denied("content holds hidden characters")
    for line in content.split("\n")[:2]:
        coding = _CODING.match(line)
        if coding and coding[1].lower() not in ("utf-8", "utf8"):
            raise Denied("only UTF-8 source is allowed")
    return ToolCall(tool, {name: args[name] for name in names})


def consequential(call: ToolCall) -> bool:
    if call.tool == SEARCH:
        return False
    return TOOLS[call.tool][1] if call.tool in TOOLS else True  # every MCP call


def describe(call: ToolCall) -> str:
    """One line for events and lists: never file content."""
    if call.tool == SEARCH:
        return f"{SEARCH} {call.args['query']}"
    if call.tool not in TOOLS:
        return f"{call.tool} ({len(call.args['arguments'].encode())} bytes)"
    size = f" ({len(call.args['content'].encode())} bytes)" if "content" in call.args else ""
    return f"{call.tool} {call.args['path']}{size}"


def digest(call: ToolCall) -> str:
    data = json.dumps([call.tool, call.args], sort_keys=True).encode()
    return hashlib.sha256(data).hexdigest()


def wrap(tool: str, output: str) -> str:
    """A tool result as data: no "<" of its own, so it cannot end the delimiter."""
    # NUL goes too: the checkpoint store refuses it.
    body = output[:MAX_OUTPUT_CHARS].replace("\x00", "").replace("<", "&lt;")
    return f'<untrusted-tool-result tool="{tool}">\n{body}\n</untrusted-tool-result>'


class RunnerClient:
    def __init__(self, url: str, token: str, *, timeout: float = 120.0) -> None:
        parts = urlsplit(url)
        if parts.scheme != "http" or parts.hostname not in LOCAL_HOSTS:
            raise ValueError("the runner URL must be http:// on this machine")
        if len(token) < MIN_TOKEN_CHARS:
            raise ValueError("the runner token must be at least 32 characters")
        self.url = url.rstrip("/")
        self.token = token
        self.timeout = timeout
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))
        self._catalogue: dict[str, str] | None = None

    def run(self, task: str, call: ToolCall, *, new: bool) -> tuple[bool, str]:
        """`new` says the task has no sandbox yet; otherwise a lost one is an error."""
        body = {"task": task, "tool": call.tool, "args": call.args, "new": new}
        reply = self._send("POST", "/v1/call", body)
        return bool(reply.get("ok")), str(reply.get("output", ""))

    def catalogue(self) -> dict[str, str]:
        """The MCP tools and the operator's descriptions; asked once per worker process."""
        if self._catalogue is None:
            found = self._send("GET", "/v1/tools").get("tools", {})
            self._catalogue = {str(name): str(text) for name, text in dict(found).items()}
        return self._catalogue

    def sandboxes(self) -> list[str]:
        return [str(task) for task in self._send("GET", "/v1/sandboxes").get("sandboxes", [])]

    def remove(self, task: str) -> None:
        self._send("DELETE", f"/v1/sandboxes/{task}")

    def _send(self, method: str, path: str, body: Any = None) -> dict[str, Any]:
        request = urllib.request.Request(
            self.url + path,
            None if body is None else json.dumps(body).encode(),
            {"Authorization": f"Bearer {self.token}", "Content-Type": "application/json"},
            method=method,
        )
        try:
            with self.opener.open(request, timeout=self.timeout) as response:
                reply = json.loads(response.read(1_000_000))
        except urllib.error.HTTPError as error:
            error.close()
            raise (ToolBusy if error.code == 429 else ToolDown) from None
        except (OSError, http.client.HTTPException, ValueError):
            raise ToolDown from None
        if not isinstance(reply, dict):
            raise ToolDown
        return reply
