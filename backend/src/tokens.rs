//! Personal access tokens (ADR 0016). A token is shown once and stored as a SHA-256 hash.
use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::auth::{AnyScope, Principal, hex, random};
use crate::error::ApiError;
use crate::extract::JsonBody;
use crate::schema::{CreatedToken, ErrorReply, Token, TokenList};
use crate::tasks::{parse, public};

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NewToken {
    name: String,
    scope: String,
    expires_in_days: Option<i32>,
}

async fn audit(
    conn: &mut PgConnection,
    user: i64,
    action: &'static str,
    token: i64,
    payload: Value,
) -> Result<(), ApiError> {
    sqlx::query(
        "INSERT INTO audit_events (actor_type, actor_id, action, target_type, target_id, outcome, payload) \
         VALUES ('user', $1, $2, 'token', $3, 'success', $4)",
    )
    .bind(user)
    .bind(action)
    .bind(token)
    .bind(sqlx::types::Json(payload))
    .execute(conn)
    .await?;
    Ok(())
}

#[utoipa::path(
    post, operation_id = "create_token", path = "/api/v1/tokens", summary = "Create a personal access token (session only)",
    request_body = NewToken,
    responses((status = 201, body = CreatedToken, description = "The token, shown once"), (status = "default", description = "Refused", body = ErrorReply))
)]
/// Session only: a token cannot mint a successor and so outlive 90 days.
pub async fn create(
    principal: Principal,
    State(pool): State<PgPool>,
    JsonBody(new): JsonBody<NewToken>,
) -> Result<Response, ApiError> {
    principal.session()?;
    if new.name.trim().is_empty() || new.name.chars().count() > 100 {
        return Err(ApiError::invalid("name must be 1 to 100 characters."));
    }
    if !matches!(new.scope.as_str(), "read" | "write") {
        return Err(ApiError::invalid("scope must be read or write."));
    }
    let days = new.expires_in_days.unwrap_or(30);
    if !(1..=90).contains(&days) {
        return Err(ApiError::invalid("expires_in_days must be 1 to 90."));
    }

    let secret = format!("dfp_{}", hex(&random::<32>()?));
    let public_id = Uuid::now_v7();
    let id = public("token_", public_id);
    let mut tx = pool.begin().await?;
    let (row, expires_at): (i64, String) = sqlx::query_as(
        "INSERT INTO personal_access_tokens (public_id, user_id, name, token_hash, scope, expires_at) \
         VALUES ($1, $2, $3, $4, $5, now() + make_interval(days => $6)) \
         RETURNING id, to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"')",
    )
    .bind(public_id)
    .bind(principal.user_id)
    .bind(&new.name)
    .bind(Sha256::digest(secret.as_bytes()).as_slice())
    .bind(&new.scope)
    .bind(days)
    .fetch_one(&mut *tx)
    .await?;
    let payload = json!({"token_id": id, "scope": new.scope});
    audit(&mut tx, principal.user_id, "token.created", row, payload).await?;
    tx.commit().await?;

    let body = CreatedToken {
        token_id: id,
        token: secret,
        name: new.name,
        scope: new.scope,
        expires_at,
    };
    Ok((
        StatusCode::CREATED,
        [(header::CACHE_CONTROL, "no-store")],
        Json(body),
    )
        .into_response())
}

type Listed = (
    Uuid,
    String,
    String,
    String,
    String,
    Option<String>,
    Option<String>,
);

#[utoipa::path(
    get, operation_id = "list_tokens", path = "/api/v1/tokens", summary = "List tokens, newest 100 (session only)",
    responses((status = 200, body = TokenList, description = "Without the secrets"), (status = "default", description = "Refused", body = ErrorReply))
)]
/// Session only. Newest first, never the secret.
pub async fn list(
    principal: Principal,
    State(pool): State<PgPool>,
) -> Result<Json<TokenList>, ApiError> {
    principal.session()?;
    // ponytail: newest 100, no cursor; add paging if anyone keeps more tokens.
    let rows: Vec<Listed> = sqlx::query_as(
        "SELECT public_id, name, scope, \
             to_char(created_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             to_char(expires_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             to_char(last_used_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"'), \
             to_char(revoked_at AT TIME ZONE 'UTC', 'YYYY-MM-DD\"T\"HH24:MI:SS.MS\"Z\"') \
         FROM personal_access_tokens WHERE user_id = $1 ORDER BY public_id DESC LIMIT 100",
    )
    .bind(principal.user_id)
    .fetch_all(&pool)
    .await?;
    let items = rows
        .into_iter()
        .map(
            |(id, name, scope, created_at, expires_at, last_used_at, revoked_at)| Token {
                token_id: public("token_", id),
                name,
                scope,
                created_at,
                expires_at,
                last_used_at,
                revoked_at,
            },
        )
        .collect();
    Ok(Json(TokenList { items }))
}

#[utoipa::path(
    delete, operation_id = "revoke_token", path = "/api/v1/tokens/{token_id}", summary = "Revoke a token",
    params(("token_id" = String, Path)),
    responses((status = 204, description = "Revoked"), (status = "default", description = "Refused", body = ErrorReply))
)]
/// A session revokes any of its user's tokens; a token, of any scope, only itself.
pub async fn revoke(
    AnyScope(principal): AnyScope,
    State(pool): State<PgPool>,
    Path(id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let public_id = parse(&id, "token_").ok_or(ApiError::NOT_FOUND)?;
    let mut tx = pool.begin().await?;
    let (row, live): (i64, bool) = sqlx::query_as(
        "SELECT id, revoked_at IS NULL FROM personal_access_tokens \
         WHERE public_id = $1 AND user_id = $2 FOR UPDATE",
    )
    .bind(public_id)
    .bind(principal.user_id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ApiError::NOT_FOUND)?;
    if principal.token_id().is_some_and(|own| own != row) {
        return Err(ApiError::FORBIDDEN);
    }
    if live {
        sqlx::query("UPDATE personal_access_tokens SET revoked_at = now() WHERE id = $1")
            .bind(row)
            .execute(&mut *tx)
            .await?;
        audit(
            &mut tx,
            principal.user_id,
            "token.revoked",
            row,
            json!({"token_id": id}),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(StatusCode::NO_CONTENT)
}
