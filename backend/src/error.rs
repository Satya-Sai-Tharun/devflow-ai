//! The one error envelope of docs/API_CONTRACTS.md section 3.
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Json, extract::Request, middleware::Next};
use serde_json::json;
use uuid::Uuid;

use crate::task::State;

#[derive(Debug, Clone, Copy)]
pub struct ApiError {
    pub status: StatusCode,
    pub code: &'static str,
    pub message: &'static str,
    pub retryable: bool,
    /// Reported as `meta.current_state` on a lifecycle conflict.
    pub current_state: Option<State>,
}

const fn error(status: StatusCode, code: &'static str, message: &'static str) -> ApiError {
    ApiError {
        status,
        code,
        message,
        retryable: false,
        current_state: None,
    }
}

impl ApiError {
    pub const MALFORMED: Self = error(
        StatusCode::BAD_REQUEST,
        "malformed_request",
        "Body is not valid JSON.",
    );
    pub const UNAUTHENTICATED: Self = error(
        StatusCode::UNAUTHORIZED,
        "unauthenticated",
        "Sign in to continue.",
    );
    pub const FORBIDDEN: Self = error(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Your role does not allow this.",
    );
    pub const CROSS_ORIGIN: Self = error(
        StatusCode::FORBIDDEN,
        "forbidden",
        "Requests from another origin are not accepted.",
    );
    pub const NOT_FOUND: Self = error(StatusCode::NOT_FOUND, "not_found", "Not found.");
    pub const KEY_REUSED: Self = error(
        StatusCode::CONFLICT,
        "conflict_idempotency_key_reuse",
        "This Idempotency-Key was used for a different request.",
    );
    pub const TASK_TERMINAL: Self = error(
        StatusCode::CONFLICT,
        "conflict_task_terminal",
        "The task has already finished.",
    );
    pub const INVALID_TRANSITION: Self = error(
        StatusCode::CONFLICT,
        "conflict_invalid_transition",
        "The task's current state does not allow this.",
    );
    pub const APPROVAL_NOT_PENDING: Self = error(
        StatusCode::CONFLICT,
        "conflict_approval_not_pending",
        "That approval is not waiting for a decision.",
    );
    pub const RATE_LIMITED: Self = ApiError {
        retryable: true,
        ..error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Too many submissions; try again in a minute.",
        )
    };
    pub const SIGN_IN_BUSY: Self = ApiError {
        retryable: true,
        ..error(
            StatusCode::TOO_MANY_REQUESTS,
            "rate_limited",
            "Too many sign-ins at once; try again shortly.",
        )
    };
    pub const TOO_LARGE: Self = error(
        StatusCode::PAYLOAD_TOO_LARGE,
        "payload_too_large",
        "Request body is too large.",
    );
    pub const MEDIA_TYPE: Self = error(
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "unsupported_media_type",
        "Content-Type must be application/json.",
    );
    pub const UNAVAILABLE: Self = ApiError {
        retryable: true,
        ..error(
            StatusCode::SERVICE_UNAVAILABLE,
            "service_unavailable",
            "Too many open streams; try again shortly.",
        )
    };
    pub const INTERNAL: Self = ApiError {
        retryable: true,
        ..error(
            StatusCode::INTERNAL_SERVER_ERROR,
            "internal_error",
            "Something went wrong.",
        )
    };

    pub const fn at(mut self, state: State) -> Self {
        self.current_state = Some(state);
        self
    }

    pub const fn invalid(message: &'static str) -> Self {
        error(StatusCode::BAD_REQUEST, "validation_failed", message)
    }
}

/// Database text can carry host or schema detail: log the kind only, answer generically.
impl From<sqlx::Error> for ApiError {
    fn from(source: sqlx::Error) -> Self {
        let kind = match source {
            sqlx::Error::Database(_) => "database",
            sqlx::Error::PoolTimedOut => "pool timeout",
            sqlx::Error::Io(_) => "connection",
            _ => "query",
        };
        tracing::error!(kind, "database request failed");
        Self::INTERNAL
    }
}

/// The body is written by `request_id`, which knows the ID.
impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut response = self.status.into_response();
        response.extensions_mut().insert(self);
        response
    }
}

tokio::task_local! {
    static REQUEST_ID: String;
}

/// The ID of the request being handled; `None` outside one. A client may choose it, so it is for
/// finding records, never for a decision.
pub(crate) fn current_request_id() -> Option<String> {
    REQUEST_ID.try_with(Clone::clone).ok()
}

/// Gives every response an `X-Request-ID` and every error its envelope.
pub async fn request_id(request: Request, next: Next) -> Response {
    let id = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            (1..=64).contains(&value.len())
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .map_or_else(|| Uuid::new_v4().to_string(), str::to_owned);

    let bearer = request.headers().contains_key(header::AUTHORIZATION);
    let mut response = REQUEST_ID.scope(id.clone(), next.run(request)).await;
    if let Some(failure) = response.extensions().get::<ApiError>().copied() {
        let mut body = json!({"error": {
            "code": failure.code,
            "message": failure.message,
            "request_id": id,
            "retryable": failure.retryable,
        }});
        if let Some(state) = failure.current_state {
            body["error"]["meta"] = json!({"current_state": state.as_str()});
        }
        response = (failure.status, Json(body)).into_response();
        if failure.status == StatusCode::TOO_MANY_REQUESTS {
            // The whole window: by then every counted submission has left it.
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        if failure.status == StatusCode::UNAUTHORIZED {
            let scheme = if bearer { "Bearer" } else { "Cookie" };
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static(scheme));
        }
    }
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert("x-request-id", value);
    }
    response
}
