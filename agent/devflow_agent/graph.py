"""Task workflow: plan, execute step by step with approval gates, verify, report.

Every task is one LangGraph thread. The caller owns authorization: it must check
who may approve before resuming a paused thread.
"""

import logging
import time
import uuid
from collections.abc import Callable
from dataclasses import dataclass
from typing import Any, NotRequired, Protocol, TypedDict

from langgraph.checkpoint.base import BaseCheckpointSaver
from langgraph.graph import END, START, StateGraph
from langgraph.types import interrupt

LOGGER = logging.getLogger(__name__)


@dataclass(frozen=True)
class Step:
    description: str
    consequential: bool = False


class Model(Protocol):
    def plan(self, task: str) -> list[Step]: ...
    def execute(self, step: Step) -> str: ...
    def verify(self, task: str, results: list[str]) -> bool: ...


class MockModel:
    """Deterministic adapter: no network, no credentials, no side effects."""

    def __init__(self, steps: list[Step], passes: bool = True) -> None:
        self.steps = steps
        self.passes = passes
        self.executed: list[Step] = []

    def plan(self, task: str) -> list[Step]:
        return list(self.steps)

    def execute(self, step: Step) -> str:
        self.executed.append(step)
        return f"done: {step.description}"

    def verify(self, task: str, results: list[str]) -> bool:
        return self.passes


class State(TypedDict):
    task: str
    # Steps are stored as plain dicts so any checkpointer can serialize them.
    steps: NotRequired[list[dict[str, Any]]]
    results: NotRequired[list[str]]
    approval: NotRequired[dict[str, Any] | None]
    approved: NotRequired[bool]
    status: NotRequired[str]
    terminal_reason: NotRequired[str]
    report: NotRequired[str]


def _failed(reason: str) -> dict[str, Any]:
    return {"status": "failed", "terminal_reason": reason, "approval": None}


def build_graph(
    model: Model,
    checkpointer: BaseCheckpointSaver,
    *,
    clock: Callable[[], float] = time.time,
    approval_ttl_seconds: float = 86400,
    max_steps: int = 10,
):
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
        # Stored before pausing, so id and deadline survive a restart.
        return {
            "status": "needs_approval",
            "approved": False,
            "approval": {
                "approval_id": str(uuid.uuid4()),
                "action": step["description"],
                "expires_at": clock() + approval_ttl_seconds,
            },
        }

    def approval(state: State) -> dict[str, Any]:
        request = state.get("approval")
        assert request is not None
        answer = interrupt(request)
        if not isinstance(answer, dict) or answer.get("approval_id") != request["approval_id"]:
            return {}  # Malformed, or for some other action: keep waiting.
        if answer.get("decision") == "expired" or clock() >= request["expires_at"]:
            return _failed("approval_expired")
        if answer.get("decision") != "approved":
            return _failed("approval_rejected")
        return {"approved": True, "status": "running"}

    def execute(state: State) -> dict[str, Any]:
        results = state.get("results", [])
        step = Step(**state.get("steps", [])[len(results)])
        if step.consequential and not state.get("approved"):
            return _failed("policy_denied")
        return {"results": [*results, model.execute(step)], "approval": None, "approved": False}

    def verify(state: State) -> dict[str, Any]:
        if not model.verify(state["task"], state.get("results", [])):
            return _failed("verification_failed")
        return {"status": "completed", "terminal_reason": "completed_verified"}

    def report(state: State) -> dict[str, Any]:
        done = len(state.get("results", []))
        return {"report": f"{state.get('terminal_reason')}: {done} step(s) executed"}

    def guarded(node: Callable[[State], dict[str, Any]]):
        def run(state: State) -> dict[str, Any]:
            try:
                return node(state)
            except Exception as error:  # noqa: BLE001 - detail may contain secrets: log the type only.
                LOGGER.warning("%s failed (%s)", node.__name__, type(error).__name__)
                return _failed("internal_error")

        return run

    def unless_failed(target: str) -> Callable[[State], str]:
        return lambda state: "report" if state.get("status") == "failed" else target

    def after_approval(state: State) -> str:
        if state.get("status") == "failed":
            return "report"
        return "execute" if state.get("approved") else "approval"

    def after_execute(state: State) -> str:
        if state.get("status") == "failed":
            return "report"
        done = len(state.get("results", []))
        return "gate" if done < len(state.get("steps", [])) else "verify"

    builder = StateGraph(State)
    builder.add_node("planner", guarded(planner))
    builder.add_node("gate", gate)
    builder.add_node("approval", approval)  # not guarded: interrupt() raises to pause
    builder.add_node("execute", guarded(execute))
    builder.add_node("verify", guarded(verify))
    builder.add_node("report", report)
    builder.add_edge(START, "planner")
    builder.add_conditional_edges("planner", unless_failed("gate"), ["gate", "report"])
    builder.add_conditional_edges(
        "gate", lambda s: "approval" if s.get("approval") else "execute", ["approval", "execute"]
    )
    builder.add_conditional_edges("approval", after_approval, ["approval", "execute", "report"])
    builder.add_conditional_edges("execute", after_execute, ["gate", "verify", "report"])
    builder.add_edge("verify", "report")
    builder.add_edge("report", END)
    return builder.compile(checkpointer=checkpointer)
