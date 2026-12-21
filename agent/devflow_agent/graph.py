"""Task workflow: plan, execute step by step with approval gates, verify, report.

Every task is one LangGraph thread. Resume a paused thread with resume(). The caller owns
authorization and expiry: it checks who may approve, and never resumes an expired gate.
"""

import logging
import secrets
import time
import uuid
from collections.abc import Callable
from dataclasses import asdict, dataclass
from typing import TYPE_CHECKING, Any, NotRequired, Protocol, TypedDict

from langgraph.checkpoint.base import BaseCheckpointSaver
from langgraph.graph import END, START, StateGraph
from langgraph.types import Command, interrupt

if TYPE_CHECKING:
    from devflow_agent.files import Files
    from devflow_agent.tools import RunnerClient

LOGGER = logging.getLogger(__name__)

# Proposed in docs/AGENT_RUNTIME.md section 6.
MAX_CALLS_PER_STEP = 5
MAX_CALLS_PER_TASK = 40
ANSWER_CHARS = 8000  # tasks.answer, migration 0011; the check sees the same text
CHECK_OUTPUT_CHARS = 2000  # tasks.check_output, migration 0018


@dataclass(frozen=True)
class Step:
    description: str
    consequential: bool = False


@dataclass(frozen=True)
class Call:
    """One model call attempt, for the usage record: counts and timing, never text."""

    kind: str
    provider: str
    model: str
    input_tokens: int
    output_tokens: int
    duration_ms: int
    outcome: str


class ModelError(Exception):
    """The model could not do its part; `reason` is the task's terminal reason."""

    def __init__(self, reason: str) -> None:
        super().__init__(reason)
        self.reason = reason


class Model(Protocol):
    calls: list[Call]

    def plan(self, task: str) -> list[Step]: ...
    def execute(self, task: str, step: Step, results: list[str]) -> str: ...
    def act(
        self,
        task: str,
        step: Step,
        results: list[str],
        observations: list[str],
        *,
        search: bool = False,
    ) -> str | tuple[object, object]:
        """The step's result, or a tool and its arguments. Only asked when there are tools.

        `search` says the workspace's files can be searched.
        """
        ...

    def answer(self, task: str, results: list[str]) -> str: ...


class MockModel:
    """Deterministic adapter: no network, no credentials, no side effects."""

    def __init__(self, steps: list[Step]) -> None:
        self.steps = steps
        self.executed: list[Step] = []
        self.calls: list[Call] = []

    def plan(self, task: str) -> list[Step]:
        # Demo switch with no side effect: lets a person try an approval gate.
        gated = task.startswith("[approval]")
        return [*self.steps, *([Step("apply the change", consequential=True)] if gated else [])]

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        self.executed.append(step)
        return f"done: {step.description}"

    def act(
        self,
        task: str,
        step: Step,
        results: list[str],
        observations: list[str],
        *,
        search: bool = False,
    ) -> str | tuple[object, object]:
        return self.execute(task, step, results)

    def answer(self, task: str, results: list[str]) -> str:
        return ""  # nothing to say: the task result stays the report line


class State(TypedDict):
    task: str
    # The submitter's Python check, and what it printed.
    check: NotRequired[str]
    check_output: NotRequired[str]
    # Steps are stored as plain dicts so any checkpointer can serialize them.
    steps: NotRequired[list[dict[str, Any]]]
    results: NotRequired[list[str]]
    answer: NotRequired[str]
    tokens: NotRequired[int]
    # The model calls of the node that just ran, for the worker to record.
    calls: NotRequired[list[dict[str, Any]]]
    approval: NotRequired[dict[str, Any] | None]
    approved: NotRequired[bool]
    decided_by: NotRequired[str]
    # Tools: the sandbox of this task, the call awaiting approval or execution, what this step
    # has seen, and the last node's calls for the worker to audit.
    sandbox: NotRequired[str]
    used_sandbox: NotRequired[bool]
    pending: NotRequired[dict[str, Any] | None]
    observations: NotRequired[list[str]]
    tool_calls: NotRequired[int]
    invocations: NotRequired[list[dict[str, Any]]]
    status: NotRequired[str]
    terminal_reason: NotRequired[str]
    report: NotRequired[str]


def uuid7() -> uuid.UUID:
    """RFC 9562 version 7: millisecond time, then random bits. Python 3.14 has uuid.uuid7."""
    value = (time.time_ns() // 1_000_000) << 80 | secrets.randbits(76)
    value = value & ~(0xF << 76) | 0x7 << 76  # version
    value = value & ~(0x3 << 62) | 0x2 << 62  # variant
    return uuid.UUID(int=value)


def _failed(reason: str) -> dict[str, Any]:
    return {"status": "failed", "terminal_reason": reason, "approval": None}


def build_graph(
    model: Model,
    checkpointer: BaseCheckpointSaver,
    *,
    max_steps: int = 10,
    max_tokens: int = 40_000,
    tools: "RunnerClient | None" = None,
    files: "Files | None" = None,
):
    # Here, not at the top: tools.py imports this module.
    from devflow_agent import tools as gateway

    def planner(state: State) -> dict[str, Any]:
        steps = model.plan(state["task"])
        if not steps:
            return _failed("internal_error")
        if len(steps) > max_steps:
            return _failed("budget_exhausted")
        return {"steps": [vars(step) for step in steps], "results": [], "status": "running"}

    def gate(state: State) -> dict[str, Any]:
        step = state.get("steps", [])[len(state.get("results", []))]
        if not step["consequential"]:
            return {"approval": None, "approved": False}
        # Stored before pausing, so the id survives a restart.
        return {
            "status": "needs_approval",
            "approved": False,
            "approval": {"approval_id": str(uuid7()), "action": step["description"]},
        }

    def approval(state: State) -> dict[str, Any]:
        request = state.get("approval")
        assert request is not None
        answer = interrupt(request)
        if not isinstance(answer, dict) or answer.get("approval_id") != request["approval_id"]:
            return {}  # Malformed, or for some other action: keep waiting.
        audit = {"decided_by": str(answer.get("decided_by", ""))}
        if answer.get("decision") != "approved":
            return {**_failed("approval_rejected"), **audit}
        return {"approved": True, "status": "running", **audit}

    def execute(state: State) -> dict[str, Any]:
        results = state.get("results", [])
        step = Step(**state.get("steps", [])[len(results)])
        if step.consequential and not state.get("approved"):
            return _failed("policy_denied")
        done = {"approval": None, "approved": False, "observations": []}
        task_id = state.get("sandbox", "")
        search = files is not None and not step.consequential and files.any(task_id)
        if step.consequential or (tools is None and not search):
            result = model.execute(state["task"], step, results)
            return {**done, "results": [*results, result]}
        observations = state.get("observations", [])
        # Passed only when it is on, so a model without files is asked as before.
        offered: dict[str, Any] = {"search": True} if search else {}
        action = model.act(state["task"], step, results, observations, **offered)
        if isinstance(action, str):
            return {**done, "results": [*results, action]}
        if len(observations) >= MAX_CALLS_PER_STEP:
            return _failed("budget_exhausted")
        if state.get("tool_calls", 0) >= MAX_CALLS_PER_TASK:
            return _failed("budget_exhausted")
        return request(state, search, *action)

    def request(state: State, search: bool, tool: object, args: object) -> dict[str, Any]:
        """Checks what the model asked for; nothing consequential runs from here."""
        observations = state.get("observations", [])
        counted = {"tool_calls": state.get("tool_calls", 0) + 1, "approval": None}
        sandbox = () if tools is None else tuple(gateway.TOOLS)
        ours = (*sandbox, gateway.SEARCH) if search else sandbox
        # The runner's MCP list is asked for only when the name is none of ours.
        listed = () if tools is None or tool in ours else tuple(tools.catalogue())
        name = str(tool) if tool in (*ours, *listed) else "unknown"
        try:
            if tools is None and tool != gateway.SEARCH:
                raise gateway.Denied("no such tool")
            call = gateway.check(tool, args, listed, search=search)
        except gateway.Denied as denied:
            seen = gateway.wrap(name, f"denied: {denied}")
            record = {"tool": name, "digest": "", "outcome": "denied", "ms": 0}
            return {**counted, "observations": [*observations, seen], "invocations": [record]}
        if call.tool == gateway.SEARCH:
            return {**counted, "pending": {"tool": call.tool, "args": call.args}}
        assert tools is not None
        shown, extra = call.args.get("path") or call.args["arguments"], {}
        if call.tool == "write_file":
            shown += "\n\n" + call.args["content"]
        elif call.tool == "run_python":
            # The approver sees the source, and exactly that source runs.
            read = gateway.ToolCall("read_file", {"path": call.args["path"]})
            ok, source = tools.run(
                state.get("sandbox", ""), read, new=not state.get("used_sandbox")
            )
            extra = {
                "used_sandbox": True,
                "invocations": [
                    {
                        "tool": "read_file",
                        "digest": gateway.digest(read),
                        "outcome": "success" if ok else "error",
                        "ms": 0,
                    }
                ],
            }
            source = source.replace("\r\n", "\n")
            # What an approval screen drops or reorders must not be able to run.
            if ok and not gateway.shows_as_is(source):
                ok, source = False, "the script holds hidden characters"
            if not ok or len(source.encode()) >= gateway.MAX_CONTENT_BYTES:
                seen = gateway.wrap(name, source if not ok else "the script is over 64 KiB")
                return {**counted, **extra, "observations": [*observations, seen]}
            call = gateway.ToolCall(call.tool, {**call.args, "content": source})
            shown += "\n\n" + source
        pending = {"tool": call.tool, "args": call.args}
        if not gateway.consequential(call):
            return {**counted, **extra, "pending": pending}
        summary = {
            k: v for k, v in call.args.items() if not (call.tool == "run_python" and k == "content")
        }
        return {
            **counted,
            **extra,
            "pending": pending,
            "status": "needs_approval",
            "approved": False,
            "approval": {
                "approval_id": str(uuid7()),
                "action": gateway.describe(gateway.ToolCall(call.tool, summary)),
                "detail": shown,
                "scope": f"{'sandbox' if call.tool in gateway.TOOLS else 'mcp'}:{call.tool}",
            },
        }

    def tool(state: State) -> dict[str, Any]:
        pending = state.get("pending")
        assert pending is not None
        call = gateway.ToolCall(pending["tool"], pending["args"])
        if gateway.consequential(call) and not state.get("approved"):
            return _failed("policy_denied")
        began = time.monotonic()
        task_id = state.get("sandbox", "")
        if call.tool == gateway.SEARCH:
            assert files is not None
            ok, output = True, files.search(task_id, call.args["query"])
        else:
            assert tools is not None
            try:
                ok, output = tools.run(task_id, call, new=not state.get("used_sandbox"))
            except gateway.ToolDown as down:
                # It may have run: the audit trail must show the call even so.
                lost = {
                    "tool": call.tool,
                    "digest": gateway.digest(call),
                    "outcome": "error",
                    "ms": int((time.monotonic() - began) * 1000),
                }
                return {**_failed(down.reason), "pending": None, "invocations": [lost]}
        record = {
            "tool": call.tool,
            "digest": gateway.digest(call),
            "outcome": "success" if ok else "error",
            "ms": int((time.monotonic() - began) * 1000),
        }
        # Without naming the call, a model cannot tell that it has already made it.
        shown = gateway.ToolCall(call.tool, call.args)
        if call.tool == "run_python":
            shown = gateway.ToolCall(call.tool, {"path": call.args["path"]})
        said = f"You called {gateway.describe(shown)}."
        if call.tool not in gateway.TOOLS and call.tool != gateway.SEARCH:
            # The size alone would not tell one call from another.
            said += f" Arguments began: {call.args['arguments'][:200].replace('<', '&lt;')}"
        seen = f"{said}\n" + gateway.wrap(call.tool, output if ok else f"error: {output}")
        return {
            "observations": [*state.get("observations", []), seen],
            "pending": None,
            # An MCP call and a search leave the task's sandbox as it was.
            "used_sandbox": state.get("used_sandbox", False) or call.tool in gateway.TOOLS,
            "approval": None,
            "approved": False,
            "status": "running",
            "invocations": [record],
        }

    def answer(state: State) -> dict[str, Any]:
        return {"answer": model.answer(state["task"], state.get("results", []))}

    def verify(state: State) -> dict[str, Any]:
        """Only an executed check verifies (SR-20); with nothing to run, nothing is claimed."""
        source = state.get("check")
        if not source or tools is None:
            return {"status": "completed", "terminal_reason": "completed_partial"}
        given = {"answer": state.get("answer", "")[:ANSWER_CHARS], "content": source}
        call = gateway.ToolCall(gateway.CHECK, given)
        record = {"tool": call.tool, "digest": gateway.digest(call), "outcome": "error", "ms": 0}
        began = time.monotonic()
        try:
            ok, output = tools.run(
                state.get("sandbox", ""), call, new=not state.get("used_sandbox")
            )
        except gateway.ToolDown as down:
            return {**_failed(down.reason), "invocations": [record]}
        record["ms"] = int((time.monotonic() - began) * 1000)
        done: dict[str, Any] = {"status": "completed", "terminal_reason": "completed_verified"}
        if ok:
            record["outcome"] = "success"
        else:
            done = _failed("verification_failed")
        output = output.replace("\x00", "")[:CHECK_OUTPUT_CHARS]
        return {**done, "check_output": output, "invocations": [record]}

    def report(state: State) -> dict[str, Any]:
        done = len(state.get("results", []))
        return {"report": f"{state.get('terminal_reason')}: {done} step(s) executed"}

    def guarded(node: Callable[[State], dict[str, Any]]):
        def run(state: State) -> dict[str, Any]:
            spent, before = state.get("tokens", 0), len(model.calls)
            if spent >= max_tokens:
                return _failed("budget_exhausted")
            try:
                update = node(state)
            except gateway.ToolBusy:
                raise  # the checkpoint stays before this node, to be run again
            except ModelError as error:
                update = _failed(error.reason)
            except Exception as error:  # noqa: BLE001 - detail may contain secrets: log the type only.
                LOGGER.warning("%s failed (%s)", node.__name__, type(error).__name__)
                update = _failed("internal_error")
            calls = model.calls[before:]
            spent += sum(c.input_tokens + c.output_tokens for c in calls)
            return {
                "invocations": [],
                **update,
                "tokens": spent,
                "calls": [asdict(c) for c in calls],
            }

        return run

    def unless_failed(target: str) -> Callable[[State], str]:
        return lambda state: "report" if state.get("status") == "failed" else target

    def after_approval(state: State) -> str:
        if state.get("status") == "failed":
            return "report"
        if not state.get("approved"):
            return "approval"
        return "tool" if state.get("pending") else "execute"

    def after_execute(state: State) -> str:
        if state.get("status") == "failed":
            return "report"
        if state.get("approval"):
            return "approval"
        if state.get("pending"):
            return "tool"
        if state.get("observations"):
            return "execute"  # the step goes on: the model sees what happened
        done = len(state.get("results", []))
        return "gate" if done < len(state.get("steps", [])) else "answer"

    builder = StateGraph(State)
    builder.add_node("planner", guarded(planner))
    builder.add_node("gate", gate)
    builder.add_node("approval", approval)  # not guarded: interrupt() raises to pause
    builder.add_node("execute", guarded(execute))
    builder.add_node("tool", guarded(tool))
    builder.add_node("answer", guarded(answer))
    builder.add_node("verify", guarded(verify))
    builder.add_node("report", report)
    builder.add_edge(START, "planner")
    builder.add_conditional_edges("planner", unless_failed("gate"), ["gate", "report"])
    builder.add_conditional_edges(
        "gate", lambda s: "approval" if s.get("approval") else "execute", ["approval", "execute"]
    )
    builder.add_conditional_edges(
        "approval", after_approval, ["approval", "execute", "tool", "report"]
    )
    builder.add_conditional_edges(
        "execute", after_execute, ["gate", "answer", "report", "approval", "tool", "execute"]
    )
    builder.add_conditional_edges("tool", unless_failed("execute"), ["execute", "report"])
    builder.add_conditional_edges("answer", unless_failed("verify"), ["verify", "report"])
    builder.add_edge("verify", "report")
    builder.add_edge("report", END)
    # A step with tools is a loop: the default limit of 25 nodes would end a long task.
    return builder.compile(checkpointer=checkpointer).with_config({"recursion_limit": 500})


def _pending_approval(graph: Any, config: Any) -> dict[str, Any] | None:
    snapshot = graph.get_state(config)
    return snapshot.values.get("approval") if snapshot.next == ("approval",) else None


def resume(graph: Any, config: Any, answer: object) -> dict[str, Any]:
    """Apply a human decision to a paused thread, rejecting anything incomplete.

    Checked here because LangGraph fails internally on Command(resume=None).
    """
    if not isinstance(answer, dict) or answer.get("decision") not in ("approved", "rejected"):
        raise ValueError("decision must be 'approved' or 'rejected'")
    for key in ("approval_id", "decided_by"):
        if not isinstance(answer.get(key), str) or not answer[key]:
            raise ValueError(f"{key} is required")
    if _pending_approval(graph, config) is None:
        raise ValueError("this task is not waiting for approval")
    return graph.invoke(Command(resume=answer), config)
