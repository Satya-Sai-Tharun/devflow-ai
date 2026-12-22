//! The one error type of the engine. The codes are listed in docs/API_CONTRACTS.md.

words!(ErrorCode {
    InvalidInput = "invalid_input",
    NotFound = "not_found",
    Conflict = "conflict",
    GitMissing = "git_missing",
    NotARepository = "not_a_repository",
    NoCommits = "no_commits",
    ProviderAuth = "provider_auth",
    ProviderCredit = "provider_credit",
    ProviderUnavailable = "provider_unavailable",
    ProviderRejected = "provider_rejected",
    KeychainUnavailable = "keychain_unavailable",
    ApplyDirty = "apply_dirty",
    ApplyConflict = "apply_conflict",
    DatabaseNewer = "database_newer",
    Internal = "internal",
});

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[ts(rename = "ErrorData")]
pub struct Error {
    pub code: ErrorCode,
    /// Can be shown to a person.
    pub message: String,
    pub detail: Option<String>,
}

impl Error {
    /// A defect or a failing disk: nothing the user typed.
    pub(crate) fn internal(message: &str) -> Self {
        Self {
            code: ErrorCode::Internal,
            message: message.into(),
            detail: None,
        }
    }
}
