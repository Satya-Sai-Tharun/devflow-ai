//! Native sign-in (ADR 0012): the signed-in browser gets a one-time code, and the app that made
//! the matching challenge exchanges it for a token. The app never sees the password.
use axum::Json;
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;

use crate::auth::{Principal, hex, random};
use crate::error::ApiError;
use crate::extract::JsonBody;
use crate::schema::ErrorReply;
use crate::tasks::public;

const CODE_SECONDS: i32 = 60;
const TOKEN_DAYS: i32 = 30;

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct CodeRequest {
    /// SHA-256 of the app's verifier, in lowercase hex.
    code_challenge: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct NativeCode {
    code: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Exchange {
    code: String,
    code_verifier: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct NativeToken {
    /// For revoking it at sign-out.
    token_id: String,
    token: String,
    expires_at: String,
}

fn created(body: impl Serialize) -> Response {
    (
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(body),
    )
        .into_response()
}

#[utoipa::path(
    post, operation_id = "create_native_code", path = "/api/v1/native/codes",
    summary = "A one-time code for a native app (session only)",
    request_body = CodeRequest,
    responses((status = 201, body = NativeCode, description = "Valid for 60 seconds, once"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn code(
    principal: Principal,
    State(pool): State<PgPool>,
    JsonBody(asked): JsonBody<CodeRequest>,
) -> Result<Response, ApiError> {
    principal.session()?;
    let challenge = asked.code_challenge;
    if challenge.len() != 64
        || !challenge
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    {
        return Err(ApiError::invalid(
            "code_challenge must be a SHA-256 in hex.",
        ));
    }
    let code = hex(&random::<32>()?);
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM native_codes WHERE expires_at <= now()")
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO native_codes (code_hash, user_id, challenge, expires_at) \
         VALUES ($1, $2, $3, now() + make_interval(secs => $4))",
    )
    .bind(Sha256::digest(code.as_bytes()).as_slice())
    .bind(principal.user_id)
    .bind(&challenge)
    .bind(f64::from(CODE_SECONDS))
    .execute(&mut *tx)
    .await?;
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, outcome) \
         VALUES ('user', $1, 'native.code_issued', 'user', $1, 'success')",
    )
    .bind(principal.user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(created(NativeCode { code }))
}

#[utoipa::path(
    post, operation_id = "exchange_native_code", path = "/api/v1/native/token",
    summary = "Exchange a one-time code for a token",
    security(()),
    request_body = Exchange,
    responses((status = 201, body = NativeToken, description = "A write token for 30 days"), (status = "default", description = "Refused", body = ErrorReply))
)]
/// Takes no credential: the code and its verifier are the proof. Every refusal looks the same.
pub async fn token(
    State(pool): State<PgPool>,
    JsonBody(given): JsonBody<Exchange>,
) -> Result<Response, ApiError> {
    let mut tx = pool.begin().await?;
    // Deleted whatever the verifier says: one try per code.
    let found: Option<(i64, String)> = sqlx::query_as(
        "DELETE FROM native_codes c USING users u WHERE c.code_hash = $1 \
         AND c.expires_at > now() AND u.id = c.user_id AND u.is_active \
         RETURNING c.user_id, c.challenge",
    )
    .bind(Sha256::digest(given.code.as_bytes()).as_slice())
    .fetch_optional(&mut *tx)
    .await?;
    let proof = hex(&Sha256::digest(given.code_verifier.as_bytes()));
    let Some((user, _)) = found.filter(|(_, challenge)| *challenge == proof) else {
        tx.commit().await?;
        return Err(ApiError::UNAUTHENTICATED);
    };

    let secret = format!("dfp_{}", hex(&random::<32>()?));
    let public_id = Uuid::now_v7();
    let (row, expires_at): (i64, String) = sqlx::query_as(
        "INSERT INTO personal_access_tokens (public_id, user_id, name, token_hash, scope, expires_at) \
         VALUES ($1, $2, 'Desktop app', $3, 'write', now() + make_interval(days => $4)) \
         RETURNING id, to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
    )
    .bind(public_id)
    .bind(user)
    .bind(Sha256::digest(secret.as_bytes()).as_slice())
    .bind(TOKEN_DAYS)
    .fetch_one(&mut *tx)
    .await?;
    let token_id = public("token_", public_id);
    let payload = json!({"token_id": token_id, "scope": "write", "via": "native"});
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, outcome, payload) \
         VALUES ('user', $1, 'token.created', 'token', $2, 'success', $3)",
    )
    .bind(user)
    .bind(row)
    .bind(sqlx::types::Json(payload))
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(created(NativeToken {
        token_id,
        token: secret,
        expires_at,
    }))
}
