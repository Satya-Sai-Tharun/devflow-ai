from typing import Any

import pytest
from langgraph.checkpoint.memory import InMemorySaver
from langgraph.types import Command

from devflow_agent.graph import MockModel, Step, build_graph, expire_if_overdue, resume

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


def answer_for(paused: Any, **changes: Any) -> dict[str, Any]:
    request = paused["__interrupt__"][0].value
    base = {"approval_id": request["approval_id"], "decision": "approved", "decided_by": "user-1"}
    return {**base, **changes}


@pytest.mark.parametrize(
    "changes",
    [{"approval_id": ""}, {"decision": "yes"}, {"decision": "expired"}, {"decided_by": ""}],
)
def test_resume_refuses_an_incomplete_decision(changes: dict[str, Any]) -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    with pytest.raises(ValueError):
        resume(graph, config, answer_for(paused, **changes))
    assert model.executed == []


@pytest.mark.parametrize("answer", [None, 42])
def test_resume_refuses_a_non_mapping(answer: object) -> None:
    graph, config, _ = start(MockModel([RISKY]))
    with pytest.raises(ValueError):
        resume(graph, config, answer)


def test_resume_records_who_decided() -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    state = resume(graph, config, answer_for(paused))
    assert (state["status"], state["decided_by"]) == ("completed", "user-1")


def test_resume_refuses_a_thread_that_is_not_waiting() -> None:
    graph, config, paused = start(MockModel([RISKY]))
    answer = answer_for(paused)
    resume(graph, config, answer)
    with pytest.raises(ValueError):
        resume(graph, config, answer)


def test_overdue_approval_is_expired_without_a_human() -> None:
    model = MockModel([RISKY])
    graph, config, _ = start(model)
    state = expire_if_overdue(graph, config, now=1000.0 + 86400)
    assert state is not None
    assert (state["status"], state["terminal_reason"]) == ("failed", "approval_expired")
    assert state["decided_by"] == "system"
    assert model.executed == []


def test_expiry_leaves_other_threads_alone() -> None:
    graph, config, _ = start(MockModel([RISKY]))
    assert expire_if_overdue(graph, config, now=1000.0) is None
    assert graph.get_state(config).next == ("approval",)
    done, done_config, _ = start(MockModel([SAFE]))
    assert expire_if_overdue(done, done_config, now=1e12) is None
