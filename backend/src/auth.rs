//! Accounts, opaque server-side sessions and personal access tokens (ADR 0003, ADR 0016).
use std::sync::LazyLock;
use std::time::Duration;

use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use tokio::sync::Semaphore;
use uuid::Uuid;

use crate::error::ApiError;
use crate::extract::JsonBody;
use crate::schema::ErrorReply;

pub(crate) const COOKIE: &str = "session";
const COOKIE_FLAGS: &str = "Path=/; HttpOnly; Secure; SameSite=Strict";
const PASSWORD_LENGTH: std::ops::RangeInclusive<usize> = 12..=256;

pub(crate) fn random<const N: usize>() -> Result<[u8; N], ApiError> {
    let mut bytes = [0; N];
    getrandom::fill(&mut bytes).map_err(|_| ApiError::INTERNAL)?;
    Ok(bytes)
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Argon2id with the crate defaults (19 MiB, 2 passes, 1 lane).
fn hash_password(password: &str) -> Result<String, ApiError> {
    let salt = SaltString::encode_b64(&random::<16>()?).map_err(|_| ApiError::INTERNAL)?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| ApiError::INTERNAL)
}

/// Checked for unknown and locked accounts, so they take as long as a wrong password.
static DECOY: LazyLock<String> =
    LazyLock::new(|| hash_password("no account has this password").unwrap_or_default());

/// Creates a user and the workspace they own. Only the operator command calls this.
pub async fn create_user(pool: &PgPool, username: &str, password: &str) -> Result<(), String> {
    let username = username.to_ascii_lowercase();
    let allowed = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
    if !(3..=64).contains(&username.len()) || !username.bytes().all(allowed) {
        return Err("username must be 3 to 64 letters, digits, '-', '_' or '.'".into());
    }
    if !PASSWORD_LENGTH.contains(&password.chars().count()) {
        return Err("password must be 12 to 256 characters".into());
    }
    let password = password.to_owned();
    let hash = tokio::task::spawn_blocking(move || hash_password(&password))
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or("password hashing failed")?;

    let failed = |error: sqlx::Error| match error.as_database_error() {
        Some(database) if database.is_unique_violation() => "that username is taken".to_owned(),
        _ => "the database refused the new user".to_owned(),
    };
    let mut tx = pool.begin().await.map_err(failed)?;
    let user: i64 = sqlx::query_scalar(
        "INSERT INTO users (public_id, display_name, username, password_hash) \
         VALUES ($1, $2, $2, $3) RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(&username)
    .bind(hash)
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    let workspace: i64 = sqlx::query_scalar(
        "INSERT INTO workspaces (public_id, name, owner_id) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(Uuid::now_v7())
    .bind(&username)
    .bind(user)
    .fetch_one(&mut *tx)
    .await
    .map_err(failed)?;
    sqlx::query(
        "INSERT INTO workspace_members (workspace_id, user_id, role) VALUES ($1, $2, 'owner')",
    )
    .bind(workspace)
    .bind(user)
    .execute(&mut *tx)
    .await
    .map_err(failed)?;
    tx.commit().await.map_err(failed)
}

// Argon2id takes 19 MiB a check and anyone may ask for one, so only a few run at once.
const PASSWORD_CHECK_LIMIT: u32 = 4;
static PASSWORD_CHECKS: Semaphore = Semaphore::const_new(PASSWORD_CHECK_LIMIT as usize);
const PASSWORD_CHECK_WAIT: Duration = Duration::from_secs(5);

#[derive(Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Credentials {
    username: String,
    password: String,
}

#[utoipa::path(
    post, path = "/api/v1/session", summary = "Sign in",
    request_body = Credentials,
    security(()),
    responses((status = 204, description = "The session cookie is set"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn login(
    State(pool): State<PgPool>,
    JsonBody(credentials): JsonBody<Credentials>,
) -> Result<Response, ApiError> {
    let Credentials { username, password } = credentials;
    if !PASSWORD_LENGTH.contains(&password.chars().count()) {
        return Err(ApiError::UNAUTHENTICATED);
    }
    // Before the attempt is counted, so a turned-away sign-in locks nobody out.
    let permit = tokio::time::timeout(PASSWORD_CHECK_WAIT, PASSWORD_CHECKS.acquire())
        .await
        .map_err(|_| ApiError::SIGN_IN_BUSY)?
        .map_err(|_| ApiError::INTERNAL)?;
    // The attempt is counted before the password is checked, so parallel guesses
    // cannot slip past the limit. A locked or unknown account returns no row.
    let account: Option<(i64, String)> = sqlx::query_as(
        "UPDATE users SET \
           failed_login_count = CASE WHEN locked_until IS NULL THEN failed_login_count + 1 ELSE 1 END, \
           locked_until = CASE WHEN locked_until IS NULL AND failed_login_count + 1 >= 5 \
                          THEN now() + interval '15 minutes' END \
         WHERE username = $1 AND is_active AND (locked_until IS NULL OR locked_until <= now()) \
         RETURNING id, password_hash",
    )
    .bind(username.to_ascii_lowercase())
    .fetch_optional(&pool)
    .await?;

    let known = account.as_ref().map(|(_, hash)| hash.clone());
    let matches = tokio::task::spawn_blocking(move || {
        let _held = permit; // until the hashing ends, even if the request is dropped
        let stored = known.unwrap_or_else(|| DECOY.clone());
        PasswordHash::new(&stored).is_ok_and(|hash| {
            Argon2::default()
                .verify_password(password.as_bytes(), &hash)
                .is_ok()
        })
    })
    .await
    .map_err(|_| ApiError::INTERNAL)?;
    let Some((user, _)) = account.filter(|_| matches) else {
        return Err(ApiError::UNAUTHENTICATED);
    };

    let token = hex(&random::<32>()?);
    let mut tx = pool.begin().await?;
    sqlx::query("UPDATE users SET failed_login_count = 0, locked_until = NULL WHERE id = $1")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, expires_at) \
         VALUES ($1, $2, now() + interval '7 days')",
    )
    .bind(Sha256::digest(token.as_bytes()).as_slice())
    .bind(user)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;

    let cookie = format!("{COOKIE}={token}; {COOKIE_FLAGS}; Max-Age=604800");
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

#[utoipa::path(
    delete, path = "/api/v1/session", summary = "Sign out",
    responses((status = 204, description = "The session is revoked"), (status = "default", description = "Refused", body = ErrorReply))
)]
pub async fn logout(
    State(pool): State<PgPool>,
    principal: Principal,
) -> Result<Response, ApiError> {
    sqlx::query("UPDATE sessions SET revoked_at = now() WHERE token_hash = $1")
        .bind(principal.session()?)
        .execute(&pool)
        .await?;
    let cookie = format!("{COOKIE}=; {COOKIE_FLAGS}; Max-Age=0");
    Ok((StatusCode::NO_CONTENT, [(header::SET_COOKIE, cookie)]).into_response())
}

/// The signed-in caller. Every protected handler takes one.
/// A `read` token gets `403` on any method but `GET` and `HEAD`, so new routes deny it by default.
pub struct Principal {
    pub user_id: i64,
    credential: Credential,
}

enum Credential {
    Session(Vec<u8>),
    Token { id: i64, write: bool },
}

impl Principal {
    /// The session hash; a token gets `403`, so no token manages sessions or tokens.
    pub(crate) fn session(&self) -> Result<&[u8], ApiError> {
        match &self.credential {
            Credential::Session(hash) => Ok(hash),
            Credential::Token { .. } => Err(ApiError::FORBIDDEN),
        }
    }

    /// Proposed: an open stream re-checks its grant with the sign-in rules but does not
    /// refresh `last_seen_at`, so streaming alone does not keep an idle session alive.
    pub(crate) async fn revalidate(&self, pool: &PgPool) -> Result<(), ApiError> {
        let query = match &self.credential {
            Credential::Session(hash) => sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM sessions s \
                 JOIN users u ON u.id = s.user_id AND u.is_active \
                 WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now() \
                   AND s.last_seen_at > now() - interval '8 hours')",
            )
            .bind(hash.as_slice()),
            Credential::Token { id, .. } => sqlx::query_scalar::<_, bool>(
                "SELECT EXISTS (SELECT 1 FROM personal_access_tokens t \
                 JOIN users u ON u.id = t.user_id AND u.is_active \
                 WHERE t.id = $1 AND t.revoked_at IS NULL AND t.expires_at > now())",
            )
            .bind(*id),
        };
        if query.fetch_one(pool).await? {
            Ok(())
        } else {
            Err(ApiError::UNAUTHENTICATED)
        }
    }

    pub(crate) fn token_id(&self) -> Option<i64> {
        match self.credential {
            Credential::Token { id, .. } => Some(id),
            Credential::Session(_) => None,
        }
    }
}

/// The caller whatever their token's scope. Only token revocation takes this.
pub struct AnyScope(pub Principal);

impl FromRequestParts<PgPool> for AnyScope {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, pool: &PgPool) -> Result<Self, ApiError> {
        authenticate(parts, pool).await.map(Self)
    }
}

impl FromRequestParts<PgPool> for Principal {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, pool: &PgPool) -> Result<Self, ApiError> {
        let principal = authenticate(parts, pool).await?;
        let read_only = matches!(principal.credential, Credential::Token { write: false, .. });
        if read_only && !matches!(parts.method, Method::GET | Method::HEAD) {
            return Err(ApiError::FORBIDDEN);
        }
        Ok(principal)
    }
}

/// An `Authorization` header wins: if it is bad, the cookie is never tried.
async fn authenticate(parts: &Parts, pool: &PgPool) -> Result<Principal, ApiError> {
    if let Some(value) = parts.headers.get(header::AUTHORIZATION) {
        let token = value
            .to_str()
            .ok()
            .and_then(|value| value.strip_prefix("Bearer "))
            .filter(|token| token.len() == 68 && token.starts_with("dfp_"))
            .ok_or(ApiError::UNAUTHENTICATED)?;
        let (id, user_id, write, stale): (i64, i64, bool, bool) = sqlx::query_as(
            "SELECT t.id, t.user_id, t.scope = 'write', \
                 t.last_used_at IS NULL OR t.last_used_at < now() - interval '1 minute' \
             FROM personal_access_tokens t JOIN users u ON u.id = t.user_id AND u.is_active \
             WHERE t.token_hash = $1 AND t.revoked_at IS NULL AND t.expires_at > now()",
        )
        .bind(Sha256::digest(token.as_bytes()).as_slice())
        .fetch_optional(pool)
        .await?
        .ok_or(ApiError::UNAUTHENTICATED)?;
        if stale {
            sqlx::query("UPDATE personal_access_tokens SET last_used_at = now() WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?;
        }
        return Ok(Principal {
            user_id,
            credential: Credential::Token { id, write },
        });
    }

    let token = parts
        .headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix("session="))
        .filter(|token| token.len() == 64)
        .ok_or(ApiError::UNAUTHENTICATED)?;
    let session = Sha256::digest(token.as_bytes()).to_vec();

    let (user_id, stale): (i64, bool) = sqlx::query_as(
        "SELECT s.user_id, s.last_seen_at < now() - interval '1 minute' \
         FROM sessions s JOIN users u ON u.id = s.user_id AND u.is_active \
         WHERE s.token_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now() \
           AND s.last_seen_at > now() - interval '8 hours'",
    )
    .bind(session.as_slice())
    .fetch_optional(pool)
    .await?
    .ok_or(ApiError::UNAUTHENTICATED)?;
    if stale {
        sqlx::query("UPDATE sessions SET last_seen_at = now() WHERE token_hash = $1")
            .bind(session.as_slice())
            .execute(pool)
            .await?;
    }
    Ok(Principal {
        user_id,
        credential: Credential::Session(session),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each check takes 19 MiB, so only a few run at once; the rest are turned away.
    #[tokio::test]
    async fn sign_in_waits_for_a_free_password_check_and_gives_up() {
        let taken = PASSWORD_CHECKS.acquire_many(PASSWORD_CHECK_LIMIT).await;
        // Never connected: the refusal comes before the database is asked.
        let pool = PgPool::connect_lazy("postgres://nobody@127.0.0.1:1/none").unwrap();
        let body = JsonBody(Credentials {
            username: "anyone".into(),
            password: "correct horse battery".into(),
        });
        let refused = login(State(pool), body).await.err().unwrap();
        assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
        drop(taken);
    }
}
