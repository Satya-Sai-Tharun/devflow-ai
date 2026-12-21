//! The bodies the API returns. Handlers serialize these types and `docs/openapi.json` is
//! generated from them, so the document cannot describe a different shape.
//!
//! `required` on an `Option` means the field is always present, as `null` when unknown.
use serde::Serialize;
use serde_json::Value;
use utoipa::ToSchema;

#[derive(Serialize, ToSchema)]
pub struct Health {
    /// `ok`, or `degraded` when the database is not ready.
    pub status: &'static str,
}

#[derive(Serialize, ToSchema)]
pub struct WorkspaceFile {
    pub file_id: String,
    pub name: String,
    pub size_bytes: i32,
    pub created_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct FileList {
    pub items: Vec<WorkspaceFile>,
}

#[derive(Serialize, ToSchema)]
pub struct TaskAccepted {
    pub task_id: String,
    pub status: String,
    pub created_at: String,
    pub status_url: String,
    pub events_url: String,
    /// Only in the answer to a retry.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_of: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct Task {
    pub task_id: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub status_url: String,
    pub events_url: String,
    pub attempt: i32,
    #[schema(required)]
    pub started_at: Option<String>,
    #[schema(required)]
    pub finished_at: Option<String>,
    pub cancellation: Cancellation,
    #[schema(required)]
    pub pending_approval: Option<PendingApproval>,
    #[schema(required)]
    pub result: Option<TaskResult>,
    #[schema(required)]
    pub retry_of: Option<String>,
    /// `null` for a viewer of someone else's task.
    #[schema(required)]
    pub prompt: Option<String>,
    /// The submitter's Python check; shown to whoever may read the prompt.
    #[schema(required)]
    pub check: Option<String>,
    /// What the check printed, cut at 2000 characters; `null` until it has run.
    #[schema(required)]
    pub check_output: Option<String>,
    #[schema(required)]
    pub terminal_reason: Option<String>,
    #[schema(required)]
    pub progress: Option<Progress>,
}

#[derive(Serialize, ToSchema)]
pub struct Cancellation {
    pub requested: bool,
    #[schema(required)]
    pub requested_at: Option<String>,
    pub confirmed: bool,
    #[schema(required)]
    pub confirmed_at: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct PendingApproval {
    pub approval_id: String,
    pub requested_at: String,
    pub expires_at: String,
    #[schema(value_type = String)]
    pub scope: Value,
    pub summary: String,
    /// The whole of what would be allowed, written by the model; `null` for who may not read
    /// the prompt.
    #[schema(required)]
    pub detail: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct TaskResult {
    /// Untrusted model output: show it as text, never as markup.
    pub summary: String,
    pub truncated: bool,
    pub verification: Verification,
}

#[derive(Serialize, ToSchema)]
pub struct Verification {
    /// `passed` or `failed`.
    pub status: String,
}

/// Advisory; only while the task is running.
#[derive(Serialize, ToSchema)]
pub struct Progress {
    /// `planning`, `executing` or `verifying`.
    pub stage: String,
}

#[derive(Serialize, ToSchema)]
pub struct TaskList {
    pub items: Vec<TaskListItem>,
    pub page: PageInfo,
}

#[derive(Serialize, ToSchema)]
pub struct TaskListItem {
    pub task_id: String,
    pub status: String,
    pub created_at: String,
    pub updated_at: String,
    pub status_url: String,
    pub events_url: String,
    #[schema(required)]
    pub result: Option<ListedResult>,
    /// The first 200 characters; `null` when the prompt is.
    #[schema(required)]
    pub prompt_preview: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct ListedResult {
    pub verification: Verification,
}

#[derive(Serialize, ToSchema)]
pub struct PageInfo {
    #[schema(required)]
    pub next_cursor: Option<String>,
    pub has_more: bool,
}

#[derive(Serialize, ToSchema)]
pub struct CancelAccepted {
    pub task_id: String,
    pub status: String,
    pub cancellation: Cancellation,
}

#[derive(Serialize, ToSchema)]
pub struct Decided {
    pub task_id: String,
    pub status: String,
    pub approval: DecidedApproval,
}

#[derive(Serialize, ToSchema)]
pub struct DecidedApproval {
    pub approval_id: String,
    /// `approve` or `reject`.
    pub decision: &'static str,
    #[schema(required)]
    pub decided_at: Option<String>,
    #[schema(required)]
    pub decided_by: Option<String>,
    #[schema(value_type = String)]
    pub scope: Value,
}

#[derive(Serialize, ToSchema)]
pub struct CreatedToken {
    pub token_id: String,
    /// Shown only here.
    pub token: String,
    pub name: String,
    pub scope: String,
    pub expires_at: String,
}

#[derive(Serialize, ToSchema)]
pub struct TokenList {
    pub items: Vec<Token>,
}

#[derive(Serialize, ToSchema)]
pub struct Token {
    pub token_id: String,
    pub name: String,
    pub scope: String,
    pub created_at: String,
    pub expires_at: String,
    #[schema(required)]
    pub last_used_at: Option<String>,
    #[schema(required)]
    pub revoked_at: Option<String>,
}

/// The envelope of every refusal.
#[derive(ToSchema)]
pub struct ErrorReply {
    pub error: ErrorBody,
}

#[derive(ToSchema)]
pub struct ErrorBody {
    pub code: String,
    pub message: String,
    /// Equals the `X-Request-ID` response header.
    pub request_id: String,
    pub retryable: bool,
    pub meta: Option<ErrorMeta>,
}

#[derive(ToSchema)]
pub struct ErrorMeta {
    pub current_state: String,
}
