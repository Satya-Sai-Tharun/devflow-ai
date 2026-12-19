//! Serves the exported web app as the router's fallback, from the same origin as the API.
use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use axum::Router;
use axum::extract::Request;
use axum::http::{HeaderValue, StatusCode, header};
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

/// Each page runs only its own inline scripts, so the header does not grow with the app.
#[derive(Clone)]
struct Policies {
    pages: Arc<HashMap<String, HeaderValue>>,
    other: HeaderValue,
}

fn header_value(hashes: &[&str]) -> Result<HeaderValue, WebError> {
    let mut scripts = String::from("script-src 'self'");
    for hash in hashes {
        scripts.push_str(&format!(" '{hash}'"));
    }
    let policy = format!(
        "default-src 'self'; {scripts}; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
         object-src 'none'; base-uri 'none'; frame-ancestors 'none'; form-action 'self'"
    );
    HeaderValue::from_str(&policy).map_err(|_| WebError("csp-hashes.txt is not text".into()))
}

/// The build lists `<page> <hash>` for each inline script; nothing else inline may run.
fn policies(dir: &Path) -> Result<Policies, WebError> {
    let list = fs::read_to_string(dir.join("csp-hashes.txt"))
        .map_err(|_| WebError("csp-hashes.txt is missing or unreadable".into()))?;
    let mut pages: HashMap<&str, Vec<&str>> = HashMap::new();
    for line in list.lines().filter(|line| !line.is_empty()) {
        // A quote, space or semicolon would let a line add to the policy.
        let base64 = |c: char| c.is_ascii_alphanumeric() || "+/=".contains(c);
        let (page, hash) = line
            .split_once(' ')
            .filter(|(_, hash)| {
                hash.strip_prefix("sha256-")
                    .is_some_and(|digest| digest.chars().all(base64))
            })
            .ok_or_else(|| WebError("csp-hashes.txt has a line that is not a hash".into()))?;
        pages.entry(page).or_default().push(hash);
    }
    let pages = pages
        .into_iter()
        .map(|(page, hashes)| Ok((page.to_owned(), header_value(&hashes)?)))
        .collect::<Result<_, WebError>>()?;
    Ok(Policies {
        pages: Arc::new(pages),
        other: header_value(&[])?,
    })
}

impl Policies {
    /// The page `ServeDir` answers `path` with; anything unknown gets no inline script.
    fn of(&self, path: &str, status: StatusCode) -> HeaderValue {
        let path = path.trim_start_matches('/');
        let page = if status == StatusCode::NOT_FOUND {
            "404.html".to_owned()
        } else if path.is_empty() || path.ends_with('/') {
            format!("{path}index.html")
        } else {
            path.to_owned()
        };
        self.pages.get(&page).unwrap_or(&self.other).clone()
    }
}

pub fn attach(router: Router, dir: &Path) -> Result<Router, WebError> {
    if !dir.join("index.html").is_file() {
        return Err(WebError("index.html is missing".into()));
    }
    let policies = policies(dir)?;
    // The build writes a `.gz` beside each text file.
    let missing = ServeFile::new(dir.join("404.html")).precompressed_gzip();
    let files = ServeDir::new(dir)
        .precompressed_gzip()
        .not_found_service(missing);
    let web = Router::new()
        .fallback_service(files)
        .layer(middleware::from_fn(move |request: Request, next: Next| {
            serve(policies.clone(), request, next)
        }))
        .layer(middleware::from_fn(error::request_id));
    Ok(router.fallback_service(web))
}

async fn serve(policies: Policies, request: Request, next: Next) -> Response {
    let path = request.uri().path().to_owned();
    if path == "/api" || path.starts_with("/api/") {
        return ApiError::NOT_FOUND.into_response();
    }
    let hashed = path.starts_with("/_next/static/");
    let mut response = next.run(request).await;
    let status = response.status();
    // A 304 refreshes the stored headers, so it has to repeat the long lifetime.
    let cache = if hashed && (status.is_success() || status == StatusCode::NOT_MODIFIED) {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let policy = policies.of(&path, status);
    let headers = response.headers_mut();
    headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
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
