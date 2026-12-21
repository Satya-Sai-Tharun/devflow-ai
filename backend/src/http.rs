//! HTTP routes. Handlers stay short and never run agent work.
use std::time::Duration;

use axum::extract::DefaultBodyLimit;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json, Router, middleware};
use sqlx::PgPool;
use utoipa::openapi::security::{ApiKey, ApiKeyValue, HttpAuthScheme, HttpBuilder, SecurityScheme};
use utoipa::{Modify, OpenApi};
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;

use crate::error::ApiError;
use crate::schema::{ErrorReply, Health};
use crate::{auth, decisions, error, events, files, metrics, native, tasks, tokens};

#[derive(OpenApi)]
#[openapi(
    info(title = "DevFlow AI API", description = "Conventions: docs/API_CONTRACTS.md"),
    security(("session" = []), ("token" = [])),
    modifiers(&Schemes)
)]
struct Document;

struct Schemes;

impl Modify for Schemes {
    fn modify(&self, document: &mut utoipa::openapi::OpenApi) {
        // Cargo.toml declares none, and an empty one is not valid OpenAPI.
        document.info.license = None;
        let components = document.components.get_or_insert_default();
        let cookie = ApiKey::Cookie(ApiKeyValue::new(auth::COOKIE));
        components.add_security_scheme("session", SecurityScheme::ApiKey(cookie));
        let bearer = HttpBuilder::new().scheme(HttpAuthScheme::Bearer).build();
        components.add_security_scheme("token", SecurityScheme::Http(bearer));
    }
}

/// Registering a route and documenting it are one step, so none is missing from the document.
fn routes() -> OpenApiRouter<PgPool> {
    OpenApiRouter::with_openapi(Document::openapi())
        .routes(routes!(healthz))
        .routes(routes!(readyz))
        .routes(routes!(auth::login, auth::logout))
        .routes(routes!(tokens::list, tokens::create))
        .routes(routes!(tokens::revoke))
        .routes(routes!(native::code))
        .routes(routes!(native::token))
        .routes(routes!(tasks::list, tasks::create))
        .routes(routes!(tasks::get))
        .routes(routes!(events::stream))
        .routes(routes!(decisions::cancel))
        .routes(routes!(tasks::retry))
        .routes(routes!(decisions::approve))
        .routes(routes!(files::delete))
        // Its own, larger body limit: an upload is a whole file.
        .merge(
            OpenApiRouter::new()
                .routes(routes!(files::list, files::upload))
                .layer(DefaultBodyLimit::max(files::BODY_LIMIT)),
        )
}

pub fn openapi() -> utoipa::openapi::OpenApi {
    routes().split_for_parts().1
}

/// Proposed values, approved by the owner on 2026-12-19; `Settings` can override them.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub submit_per_minute: i64,
    pub stream_lifetime: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            submit_per_minute: 60,
            stream_lifetime: Duration::from_secs(30 * 60),
        }
    }
}

pub fn router(pool: PgPool) -> Router {
    router_with(pool, Limits::default())
}

pub fn router_with(pool: PgPool, limits: Limits) -> Router {
    routes()
        .split_for_parts()
        .0
        .layer(Extension(events::slots()))
        .layer(Extension(limits))
        .layer(DefaultBodyLimit::max(64 * 1024))
        .layer(middleware::from_fn(same_origin))
        .layer(middleware::from_fn(metrics::count))
        .layer(middleware::from_fn(error::request_id))
        .with_state(pool)
}

/// `SameSite=Strict` still lets a sibling subdomain send the cookie; this does not.
fn from_here(headers: &HeaderMap) -> bool {
    let header = |name| headers.get(name).map(HeaderValue::as_bytes);
    match (header("sec-fetch-site"), header("origin")) {
        // The browser's own verdict, which no proxy in front can change.
        (Some(site), _) => matches!(site, b"same-origin" | b"none"),
        // An older browser: the origin's authority must be the one addressed.
        (None, Some(origin)) => origin
            .windows(3)
            .position(|window| window == b"://")
            .is_some_and(|at| header("host") == Some(&origin[at + 3..])),
        // No browser, so no cookie to borrow.
        (None, None) => true,
    }
}

/// A change asked for by a page from somewhere else is refused, whatever credential it carries.
async fn same_origin(request: Request, next: Next) -> Response {
    if request.method().is_safe() || from_here(request.headers()) {
        next.run(request).await
    } else {
        ApiError::CROSS_ORIGIN.into_response()
    }
}

#[utoipa::path(
    get, path = "/healthz", summary = "The process is up",
    security(()),
    responses((status = 200, body = Health, description = "Up"), (status = "default", description = "Refused", body = ErrorReply))
)]
async fn healthz() -> Json<Health> {
    Json(Health { status: "ok" })
}

#[utoipa::path(
    get, path = "/readyz", summary = "The database is ready",
    security(()),
    responses((status = 200, body = Health, description = "Ready"), (status = 503, body = Health, description = "Not ready"), (status = "default", description = "Refused", body = ErrorReply))
)]
async fn readyz(State(pool): State<PgPool>) -> (StatusCode, Json<Health>) {
    if crate::db::is_ready(&pool).await {
        (StatusCode::OK, Json(Health { status: "ok" }))
    } else {
        let status = "degraded";
        (StatusCode::SERVICE_UNAVAILABLE, Json(Health { status }))
    }
}
