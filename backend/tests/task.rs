use devflow_api::task::{State, State::*, TerminalReason, TerminalReason::*, transition};

const STATES: [State; 7] = [
    Queued,
    Running,
    NeedsApproval,
    Completed,
    Failed,
    Cancelled,
    Blocked,
];

const REASONS: [TerminalReason; 10] = [
    CompletedVerified,
    CompletedPartial,
    ApprovalRejected,
    ApprovalExpired,
    VerificationFailed,
    RetriesExhausted,
    BudgetExhausted,
    PolicyDenied,
    InternalError,
    CancelledByRequest,
];

/// The accepted table in SPEC.md, written out so the code cannot define its own truth.
const ALLOWED: [(State, State); 15] = [
    (Queued, Running),
    (Queued, Failed),
    (Queued, Cancelled),
    (Queued, Blocked),
    (Running, NeedsApproval),
    (Running, Completed),
    (Running, Failed),
    (Running, Cancelled),
    (Running, Blocked),
    (NeedsApproval, Running),
    (NeedsApproval, Failed),
    (NeedsApproval, Cancelled),
    (NeedsApproval, Blocked),
    (Blocked, Queued),
    (Blocked, Cancelled),
];

fn allowed_reasons(from: State, to: State) -> Vec<Option<TerminalReason>> {
    let codes: &[TerminalReason] = match (from, to) {
        (_, Completed) => &[CompletedVerified, CompletedPartial],
        (_, Cancelled) => &[CancelledByRequest],
        (NeedsApproval, Failed) => &[ApprovalRejected, ApprovalExpired],
        (Queued, Failed) => &[RetriesExhausted],
        (_, Failed) => &[
            VerificationFailed,
            RetriesExhausted,
            BudgetExhausted,
            PolicyDenied,
            InternalError,
        ],
        _ => return vec![None],
    };
    codes.iter().copied().map(Some).collect()
}

#[test]
fn only_the_accepted_transitions_and_reasons_pass() {
    for from in STATES {
        for to in STATES {
            let listed = ALLOWED.contains(&(from, to));
            for reason in std::iter::once(None).chain(REASONS.map(Some)) {
                let expected = listed && allowed_reasons(from, to).contains(&reason);
                assert_eq!(
                    transition(from, to, reason).is_ok(),
                    expected,
                    "{from:?} -> {to:?} ({reason:?})"
                );
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct Edge {
    from: String,
    to: String,
    reasons: Vec<Option<String>>,
}

/// The Python worker writes task states itself, so every edge it may take must be legal here.
#[test]
fn every_worker_edge_is_a_legal_transition() {
    let edges: Vec<Edge> =
        serde_json::from_str(include_str!("../../agent/devflow_agent/edges.json")).unwrap();
    assert!(!edges.is_empty());
    for edge in edges {
        let from = State::parse(&edge.from).expect("known state");
        let to = State::parse(&edge.to).expect("known state");
        for reason in edge.reasons {
            let reason = reason.map(|name| {
                *REASONS
                    .iter()
                    .find(|known| known.as_str() == name)
                    .expect("known reason")
            });
            assert!(
                transition(from, to, reason).is_ok(),
                "{from:?} -> {to:?} ({reason:?})"
            );
        }
    }
}

#[test]
fn stored_names_match_the_specification() {
    let states: Vec<_> = STATES.iter().map(|state| state.as_str()).collect();
    assert_eq!(
        states.join(","),
        "queued,running,needs_approval,completed,failed,cancelled,blocked"
    );
    let reasons: Vec<_> = REASONS.iter().map(|reason| reason.as_str()).collect();
    assert_eq!(
        reasons.join(","),
        "completed_verified,completed_partial,approval_rejected,approval_expired,\
         verification_failed,retries_exhausted,budget_exhausted,policy_denied,\
         internal_error,cancelled_by_request"
    );
}
