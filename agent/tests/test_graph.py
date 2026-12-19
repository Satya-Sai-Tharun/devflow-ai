import uuid
from typing import Any

import pytest
from langgraph.checkpoint.memory import InMemorySaver
from langgraph.types import Command

from devflow_agent.graph import Call, MockModel, ModelError, Step, build_graph, resume

SAFE = Step("read the repository")
RISKY = Step("write to the repository", consequential=True)


def start(model: MockModel, **limits: Any):
    graph = build_graph(model, InMemorySaver(), **limits)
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
    assert uuid.UUID(request["approval_id"]).version == 7  # the approvals row's public_id
    assert "expires_at" not in request  # the database owns expiry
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
        ("yes", "approval_rejected"),
    ],
)
def test_anything_but_approval_fails_without_running(decision: str, reason: str) -> None:
    model = MockModel([RISKY])
    graph, config, paused = start(model)
    state = decide(graph, config, paused, decision)
    assert (state["status"], state["terminal_reason"]) == ("failed", reason)
    assert model.executed == []


def test_the_demo_switch_adds_a_consequential_step() -> None:
    model = MockModel([SAFE])
    assert model.plan("[approval] demo") == [SAFE, Step("apply the change", consequential=True)]
    assert model.plan("demo [approval]") == [SAFE]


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
        def execute(self, task: str, step: Step, results: list[str]) -> str:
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


def test_a_model_error_keeps_its_reason() -> None:
    class Down(MockModel):
        def plan(self, task: str) -> list[Step]:
            raise ModelError("retries_exhausted")

    _, _, state = start(Down([SAFE]))
    assert (state["status"], state["terminal_reason"]) == ("failed", "retries_exhausted")


class Metered(MockModel):
    """Spends 60 tokens on every step."""

    def execute(self, task: str, step: Step, results: list[str]) -> str:
        self.calls.append(Call("execute", "test", "m", 40, 20, 1, "ok"))
        return super().execute(task, step, results)


def test_the_token_budget_stops_further_model_calls() -> None:
    model = Metered([SAFE, SAFE, SAFE])
    _, _, state = start(model, max_tokens=100)
    assert (state["status"], state["terminal_reason"]) == ("failed", "budget_exhausted")
    assert len(model.executed) == 2
    assert state["tokens"] == 120


def test_the_answer_is_what_gets_verified() -> None:
    class Answering(MockModel):
        verified = ""

        def answer(self, task: str, results: list[str]) -> str:
            return f"{task}: {len(results)}"

        def verify(self, task: str, answer: str) -> bool:
            self.verified = answer
            return True

    model = Answering([SAFE])
    _, _, state = start(model)
    assert state["answer"] == model.verified == "demo: 1"
