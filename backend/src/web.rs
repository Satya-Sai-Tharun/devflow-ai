//! Serves the exported web app as the router's fallback, from the same origin as the API.
use std::fmt;
use std::fs;
use std::path::Path;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use tower_http::services::{ServeDir, ServeFile};

use crate::error::{self, ApiError};

#[derive(Debug)]
pub struct WebError(String);

impl fmt::Display for WebError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Invalid web app directory: {}", self.0)
    }
}

impl std::error::Error for WebError {}

/// The build lists a hash for each inline script; nothing else inline may run.
fn policy(dir: &Path) -> Result<HeaderValue, WebError> {
    let hashes = fs::read_to_string(dir.join("csp-hashes.txt"))
        .map_err(|_| WebError("csp-hashes.txt is missing or unreadable".into()))?;
    let mut scripts = String::from("script-src 'self'");
    for hash in hashes.lines().filter(|line| !line.is_empty()) {
        // A quote, space or semicolon would let a line add to the policy.
        let base64 = |c: char| c.is_ascii_alphanumeric() || "+/=".contains(c);
        if !hash
            .strip_prefix("sha256-")
            .is_some_and(|digest| digest.chars().all(base64))
        {
            return Err(WebError(
                "csp-hashes.txt has a line that is not a hash".into(),
            ));
        }
        scripts.push_str(&format!(" '{hash}'"));
    }
    let policy = format!(
        "default-src 'self'; {scripts}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    );
    HeaderValue::from_str(&policy).map_err(|_| WebError("csp-hashes.txt is not text".into()))
}

pub fn attach(router: Router, dir: &Path) -> Result<Router, WebError> {
    if !dir.join("index.html").is_file() {
        return Err(WebError("index.html is missing".into()));
    }
    let policy = policy(dir)?;
    let files = ServeDir::new(dir).not_found_service(ServeFile::new(dir.join("404.html")));
    let web = Router::new()
        .fallback_service(files)
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            serve(policy.clone(), request, next)
        }))
        .layer(middleware::from_fn(error::request_id));
    Ok(router.fallback_service(web))
}

async fn serve(policy: HeaderValue, request: Request, next: Next) -> Response {
    let path = request.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        return ApiError::NOT_FOUND.into_response();
    }
    let hashed = path.starts_with("/_next/static/");
    let mut response = next.run(request).await;
    let cache = if hashed && response.status().is_success() {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let headers = response.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    headers.insert(header::CONTENT_SECURITY_POLICY, policy);
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    response
}
