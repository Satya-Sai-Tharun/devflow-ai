from typing import Any

import pytest
from langgraph.checkpoint.memory import InMemorySaver
from langgraph.types import Command

from devflow_agent.graph import MockModel, Step, build_graph

SAFE = Step("read the repository")
RISKY = Step("write to the repository", consequential=True)


class Clock:
    now = 1000.0

    def __call__(self) -> float:
        return self.now


def start(model: MockModel, clock: Clock | None = None, **limits: Any):
    graph = build_graph(model, InMemorySaver(), clock=clock or Clock(), **limits)
    config: Any = {"configurable": {"thread_id": "task-1"}}
    return graph, config, graph.invoke({"task": "demo"}, config)


def decide(graph: Any, config: Any, paused: Any, decision: str, approval_id: str | None = None):
    request = paused["__interrupt__"][0].value
    answer = {"approval_id": approval_id or request["approval_id"], "decision": decision}
    return graph.invoke(Command(resume=answer), config)


def test_safe_plan_completes_verified() -> None:
    model = MockModel([SAFE, SAFE])
    _, _, state = start(model)
    assert (state["status"], state["terminal_reason"]) == ("completed", "completed_verified")
    assert model.executed == [SAFE, SAFE]
    assert "2 step(s)" in state["report"]


def test_consequential_step_pauses_before_running() -> None:
    model = MockModel([RISKY])
    _, _, paused = start(model)
    request = paused["__interrupt__"][0].value
    assert request["action"] == RISKY.description
    assert request["expires_at"] == 1000.0 + 86400
    assert paused["status"] == "needs_approval"
    assert model.executed == []


def test_approval_resumes_and_runs_the_step_once() -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    state = decide(graph, config, paused, "approved")
    assert state["status"] == "completed"
    assert model.executed == [RISKY]


@pytest.mark.parametrize(
    ("decision", "reason"),
    [
        ("rejected", "approval_rejected"),
        ("expired", "approval_expired"),
        ("yes", "approval_rejected"),
    ],
)
def test_anything_but_approval_fails_without_running(decision: str, reason: str) -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    state = decide(graph, config, paused, decision)
    assert (state["status"], state["terminal_reason"]) == ("failed", reason)
    assert model.executed == []


def test_late_approval_is_expired() -> None:
    model, clock = MockModel([RISKY]), Clock()
    graph, config, paused = start(model, clock)
    clock.now += 86400
    state = decide(graph, config, paused, "approved")
    assert state["terminal_reason"] == "approval_expired"
    assert model.executed == []


def test_approval_for_another_action_is_ignored() -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    still_paused = decide(graph, config, paused, "approved", approval_id="stale")
    assert still_paused["__interrupt__"]
    assert model.executed == []


def test_each_consequential_step_needs_its_own_approval() -> None:
    model = MockModel([RISKY, RISKY])
    graph, config, first = start(model)
    second = decide(graph, config, first, "approved")
    stale_id = first["__interrupt__"][0].value["approval_id"]
    assert decide(graph, config, second, "approved", approval_id=stale_id)["__interrupt__"]
    assert model.executed == [RISKY]


@pytest.mark.parametrize(
    ("steps", "reason"), [([], "internal_error"), ([SAFE] * 3, "budget_exhausted")]
)
def test_empty_or_oversized_plan_fails(steps: list[Step], reason: str) -> None:
    model = MockModel(steps)
    _, _, state = start(model, max_steps=2)
    assert (state["status"], state["terminal_reason"]) == ("failed", reason)
    assert model.executed == []


def test_failed_verification_fails() -> None:
    _, _, state = start(MockModel([SAFE], passes=False))
    assert state["terminal_reason"] == "verification_failed"


def test_model_error_fails_without_leaking_detail() -> None:
    class Broken(MockModel):
        def execute(self, step: Step) -> str:
            raise RuntimeError("secret-detail")

    _, _, state = start(Broken([SAFE]))
    assert state["terminal_reason"] == "internal_error"
    assert "secret-detail" not in state["report"]


@pytest.mark.parametrize("answer", ["approved", 42, {"decision": "approved"}])
def test_malformed_decision_keeps_waiting_then_accepts_the_real_one(answer: object) -> None:
    model = MockModel([RISKY])
    graph, config, _ = start(model)
    still_paused = graph.invoke(Command(resume=answer), config)
    assert still_paused["__interrupt__"]
    assert model.executed == []
    assert decide(graph, config, still_paused, "approved")["status"] == "completed"
