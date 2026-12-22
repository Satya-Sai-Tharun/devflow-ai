//! Task lifecycle: the one place that decides which state changes are legal
//! (SPEC.md section 2, ADR 0010).
//!
//! It does not authorize anyone. `NeedsApproval -> Running` also needs a recorded
//! decision by the user, which the caller must check.

words!(State {
    Queued = "queued",
    Running = "running",
    NeedsApproval = "needs_approval",
    Blocked = "blocked",
    Completed = "completed",
    Failed = "failed",
    Cancelled = "cancelled",
});

words!(TerminalReason {
    CompletedVerified = "completed_verified",
    CompletedPartial = "completed_partial",
    VerificationFailed = "verification_failed",
    ApprovalRejected = "approval_rejected",
    ApprovalExpired = "approval_expired",
    RetriesExhausted = "retries_exhausted",
    InternalError = "internal_error",
    CancelledByRequest = "cancelled_by_request",
});

words!(BlockReason {
    ProviderAuth = "provider_auth",
    ProviderCredit = "provider_credit",
    ProviderUnavailable = "provider_unavailable",
    BudgetReached = "budget_reached",
    Interrupted = "interrupted",
    SetupFailed = "setup_failed",
    WorkspaceMissing = "workspace_missing",
});

/// Why a task is in the state it is entering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    None,
    Ended(TerminalReason),
    Blocked(BlockReason),
}

/// The lifecycle has no such edge, or the outcome does not fit it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IllegalTransition {
    pub from: State,
    pub to: State,
    pub outcome: Outcome,
}

pub fn check_transition(from: State, to: State, outcome: Outcome) -> Result<(), IllegalTransition> {
    use Outcome::Ended;
    use State::*;
    use TerminalReason::*;

    let legal = match (from, to) {
        (Queued | NeedsApproval, Running) | (Running, NeedsApproval) | (State::Blocked, Queued) => {
            outcome == Outcome::None
        }
        (Running, Completed) => {
            matches!(outcome, Ended(CompletedVerified | CompletedPartial))
        }
        // ADR 0010 amendment: no other reason is legal before the work starts.
        (Queued, Failed) => outcome == Ended(RetriesExhausted),
        (Running, Failed) => matches!(
            outcome,
            Ended(VerificationFailed | RetriesExhausted | InternalError)
        ),
        (NeedsApproval, Failed) => {
            matches!(outcome, Ended(ApprovalRejected | ApprovalExpired))
        }
        (Queued | Running | NeedsApproval | State::Blocked, Cancelled) => {
            outcome == Ended(CancelledByRequest)
        }
        (Queued | Running | NeedsApproval, State::Blocked) => {
            matches!(outcome, Outcome::Blocked(_))
        }
        _ => false,
    };
    if legal {
        Ok(())
    } else {
        Err(IllegalTransition { from, to, outcome })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::error::ErrorCode;

    fn outcomes() -> Vec<Outcome> {
        let ended = TerminalReason::ALL.iter().map(|&r| Outcome::Ended(r));
        let blocked = BlockReason::ALL.iter().map(|&r| Outcome::Blocked(r));
        [Outcome::None]
            .into_iter()
            .chain(ended)
            .chain(blocked)
            .collect()
    }

    fn accepted(from: State, to: State) -> Vec<Outcome> {
        outcomes()
            .into_iter()
            .filter(|&outcome| check_transition(from, to, outcome).is_ok())
            .collect()
    }

    #[test]
    fn every_pair_of_states_matches_the_specification() {
        use State::*;
        use TerminalReason::*;

        let ended = |reasons: &[TerminalReason]| -> Vec<Outcome> {
            reasons.iter().map(|&r| Outcome::Ended(r)).collect()
        };
        let none = vec![Outcome::None];
        let any_block: Vec<Outcome> = BlockReason::ALL
            .iter()
            .map(|&r| Outcome::Blocked(r))
            .collect();
        let cancel = ended(&[CancelledByRequest]);

        let legal = [
            (Queued, Running, none.clone()),
            (Queued, Failed, ended(&[RetriesExhausted])),
            (Queued, Cancelled, cancel.clone()),
            (Queued, Blocked, any_block.clone()),
            (Running, NeedsApproval, none.clone()),
            (
                Running,
                Completed,
                ended(&[CompletedVerified, CompletedPartial]),
            ),
            (
                Running,
                Failed,
                ended(&[VerificationFailed, RetriesExhausted, InternalError]),
            ),
            (Running, Cancelled, cancel.clone()),
            (Running, Blocked, any_block.clone()),
            (NeedsApproval, Running, none.clone()),
            (
                NeedsApproval,
                Failed,
                ended(&[ApprovalRejected, ApprovalExpired]),
            ),
            (NeedsApproval, Cancelled, cancel.clone()),
            (NeedsApproval, Blocked, any_block),
            (State::Blocked, Queued, none),
            (State::Blocked, Cancelled, cancel),
        ];

        assert_eq!(State::ALL.len() * State::ALL.len(), 49);
        assert_eq!(legal.len(), 15);
        for &from in State::ALL {
            for &to in State::ALL {
                let expected = legal
                    .iter()
                    .find(|(f, t, _)| (*f, *t) == (from, to))
                    .map(|(_, _, outcomes)| outcomes.clone())
                    .unwrap_or_default();
                assert_eq!(accepted(from, to), expected, "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn final_states_have_no_way_out() {
        for from in [State::Completed, State::Failed, State::Cancelled] {
            for &to in State::ALL {
                assert_eq!(accepted(from, to), [], "{from:?} -> {to:?}");
            }
        }
    }

    #[test]
    fn a_reason_must_fit_its_state() {
        let wrong = [
            (
                State::Running,
                State::Completed,
                Outcome::Ended(TerminalReason::VerificationFailed),
            ),
            (State::Running, State::Completed, Outcome::None),
            (State::Running, State::Blocked, Outcome::None),
            (
                State::Queued,
                State::Running,
                Outcome::Ended(TerminalReason::InternalError),
            ),
            (
                State::Queued,
                State::Running,
                Outcome::Blocked(BlockReason::Interrupted),
            ),
        ];
        for (from, to, outcome) in wrong {
            assert_eq!(
                check_transition(from, to, outcome),
                Err(IllegalTransition { from, to, outcome })
            );
        }
    }

    #[test]
    fn approval_reasons_only_come_from_needs_approval() {
        for reason in [
            TerminalReason::ApprovalRejected,
            TerminalReason::ApprovalExpired,
        ] {
            for &from in State::ALL {
                let result = check_transition(from, State::Failed, Outcome::Ended(reason));
                assert_eq!(
                    result.is_ok(),
                    from == State::NeedsApproval,
                    "{from:?} {reason:?}"
                );
            }
        }
    }

    /// Every value is listed with its own word, in order.
    macro_rules! assert_words {
        ($name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
            let actual: Vec<_> = $name::ALL.iter().map(|&v| (v, v.as_str())).collect();
            assert_eq!(actual, [$(($name::$variant, $word)),+]);
        };
    }

    #[test]
    fn each_state_has_its_database_word() {
        assert_words!(State {
            Queued = "queued",
            Running = "running",
            NeedsApproval = "needs_approval",
            Blocked = "blocked",
            Completed = "completed",
            Failed = "failed",
            Cancelled = "cancelled",
        });
    }

    #[test]
    fn each_terminal_reason_has_its_database_word() {
        assert_words!(TerminalReason {
            CompletedVerified = "completed_verified",
            CompletedPartial = "completed_partial",
            VerificationFailed = "verification_failed",
            ApprovalRejected = "approval_rejected",
            ApprovalExpired = "approval_expired",
            RetriesExhausted = "retries_exhausted",
            InternalError = "internal_error",
            CancelledByRequest = "cancelled_by_request",
        });
    }

    #[test]
    fn each_block_reason_has_its_database_word() {
        assert_words!(BlockReason {
            ProviderAuth = "provider_auth",
            ProviderCredit = "provider_credit",
            ProviderUnavailable = "provider_unavailable",
            BudgetReached = "budget_reached",
            Interrupted = "interrupted",
            SetupFailed = "setup_failed",
            WorkspaceMissing = "workspace_missing",
        });
    }

    #[test]
    fn words_round_trip() {
        // The database's own words: each must be quoted in the schema.
        const SCHEMA: &str = include_str!("../migrations/0001_initial.sql");

        macro_rules! round_trip {
            ($name:ident) => {
                for &value in $name::ALL {
                    assert_eq!($name::parse(value.as_str()), Some(value));
                }
                assert_eq!($name::parse("nonsense"), None);
            };
        }
        round_trip!(State);
        round_trip!(TerminalReason);
        round_trip!(BlockReason);
        round_trip!(ErrorCode);

        let stored = State::ALL
            .iter()
            .map(|v| v.as_str())
            .chain(TerminalReason::ALL.iter().map(|v| v.as_str()))
            .chain(BlockReason::ALL.iter().map(|v| v.as_str()));
        for word in stored {
            assert!(SCHEMA.contains(&format!("'{word}'")), "{word}");
        }

        // docs/API_CONTRACTS.md, "Errors".
        let codes: Vec<_> = ErrorCode::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(
            codes.join(" "),
            "invalid_input not_found conflict git_missing not_a_repository no_commits \
             provider_auth provider_credit provider_unavailable provider_rejected \
             keychain_unavailable apply_dirty apply_conflict database_newer internal"
        );
    }
}
