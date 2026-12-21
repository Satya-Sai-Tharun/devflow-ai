//! Task lifecycle: the one place that decides which state changes are legal
//! (SPEC.md "Task lifecycle", ADR 0010).
//!
//! It does not authorize anyone. `NeedsApproval -> Running` also needs a recorded
//! decision by an authorized human, which the caller must check.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Queued,
    Running,
    NeedsApproval,
    Completed,
    Failed,
    Cancelled,
    Blocked,
}

impl State {
    pub fn parse(text: &str) -> Option<Self> {
        use State::*;
        [
            Queued,
            Running,
            NeedsApproval,
            Completed,
            Failed,
            Cancelled,
            Blocked,
        ]
        .into_iter()
        .find(|state| state.as_str() == text)
    }

    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::NeedsApproval => "needs_approval",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Blocked => "blocked",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TerminalReason {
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
}

impl TerminalReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::CompletedVerified => "completed_verified",
            Self::CompletedPartial => "completed_partial",
            Self::ApprovalRejected => "approval_rejected",
            Self::ApprovalExpired => "approval_expired",
            Self::VerificationFailed => "verification_failed",
            Self::RetriesExhausted => "retries_exhausted",
            Self::BudgetExhausted => "budget_exhausted",
            Self::PolicyDenied => "policy_denied",
            Self::InternalError => "internal_error",
            Self::CancelledByRequest => "cancelled_by_request",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TransitionError {
    /// The lifecycle has no such edge.
    NotAllowed,
    /// The terminal reason is missing, unexpected, or wrong for this edge.
    WrongReason,
}

pub fn transition(
    from: State,
    to: State,
    reason: Option<TerminalReason>,
) -> Result<(), TransitionError> {
    use State::*;
    use TerminalReason::*;

    let allowed = matches!(
        (from, to),
        (Queued, Running | Failed | Cancelled | Blocked)
            | (
                Running,
                NeedsApproval | Completed | Failed | Cancelled | Blocked
            )
            | (NeedsApproval, Running | Failed | Cancelled | Blocked)
            | (Blocked, Queued | Cancelled)
    );
    if !allowed {
        return Err(TransitionError::NotAllowed);
    }
    let reason_fits = match (from, to) {
        (_, Completed) => matches!(reason, Some(CompletedVerified | CompletedPartial)),
        (_, Cancelled) => reason == Some(CancelledByRequest),
        (NeedsApproval, Failed) => matches!(reason, Some(ApprovalRejected | ApprovalExpired)),
        // Dispatch dead-lettered before the work started (ADR 0010 amendment, 2026-12-19).
        (Queued, Failed) => reason == Some(RetriesExhausted),
        (_, Failed) => matches!(
            reason,
            Some(
                VerificationFailed
                    | RetriesExhausted
                    | BudgetExhausted
                    | PolicyDenied
                    | InternalError
            )
        ),
        _ => reason.is_none(),
    };
    if reason_fits {
        Ok(())
    } else {
        Err(TransitionError::WrongReason)
    }
}
