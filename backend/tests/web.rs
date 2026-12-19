//! Serving the exported web app. No database: these routes never touch the pool.
use std::fs;
use std::path::PathBuf;

use axum::Router;
use axum::body::Body;
use axum::http::{Request, Response, header};
use devflow_api::{http, web};
use http_body_util::BodyExt;
use sqlx::postgres::PgPoolOptions;
use tower::ServiceExt;

const CSP: &str = "default-src 'self'; script-src 'self' 'sha256-abc'; \
    style-src 'self' 'unsafe-inline'; img-src 'self' data:; object-src 'none'; \
    base-uri 'none'; frame-ancestors 'none'; form-action 'self'";

fn export(hashes: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("devflow-web-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(dir.join("task")).unwrap();
    fs::create_dir_all(dir.join("_next/static")).unwrap();
    fs::write(dir.join("index.html"), "home").unwrap();
    fs::write(dir.join("task/index.html"), "task page").unwrap();
    fs::write(dir.join("404.html"), "missing page").unwrap();
    fs::write(dir.join("_next/static/a.js"), "a()").unwrap();
    if let Some(hashes) = hashes {
        fs::write(dir.join("csp-hashes.txt"), hashes).unwrap();
    }
    dir
}

fn api() -> Router {
    let pool = PgPoolOptions::new()
        .connect_lazy("postgres://x:x@127.0.0.1:1/x")
        .unwrap();
    http::router(pool)
}

async fn call(method: &str, path: &str) -> (Response<()>, String) {
    let app = web::attach(api(), &export(Some("index.html sha256-abc\n"))).unwrap();
    let request = Request::builder()
        .method(method)
        .uri(path)
        .body(Body::empty())
        .unwrap();
    let (parts, body) = app.oneshot(request).await.unwrap().into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    (
        Response::from_parts(parts, ()),
        String::from_utf8_lossy(&body).into_owned(),
    )
}

fn value<'a>(response: &'a Response<()>, name: &str) -> &'a str {
    response
        .headers()
        .get(name)
        .map_or("", |value| value.to_str().unwrap())
}

#[tokio::test]
async fn pages_carry_the_security_headers() {
    let (response, body) = call("GET", "/").await;
    assert_eq!((response.status().as_u16(), body.as_str()), (200, "home"));
    assert_eq!(value(&response, "content-security-policy"), CSP);
    assert_eq!(value(&response, "x-content-type-options"), "nosniff");
    assert_eq!(value(&response, "referrer-policy"), "no-referrer");
    assert_eq!(value(&response, "cache-control"), "no-cache");
    assert!(!value(&response, "x-request-id").is_empty());
}

#[tokio::test]
async fn hashed_assets_are_cached_for_good() {
    let (response, _) = call("GET", "/_next/static/a.js").await;
    assert_eq!(
        value(&response, "cache-control"),
        "public, max-age=31536000, immutable"
    );
    let (missing, _) = call("GET", "/_next/static/none.js").await;
    assert_eq!(value(&missing, "cache-control"), "no-cache");
}

#[tokio::test]
async fn a_revalidated_asset_stays_cached_for_good() {
    let app = web::attach(api(), &export(Some("index.html sha256-abc\n"))).unwrap();
    let get = |since: Option<String>| {
        let mut request = Request::builder().uri("/_next/static/a.js");
        if let Some(since) = since {
            request = request.header(header::IF_MODIFIED_SINCE, since);
        }
        app.clone().oneshot(request.body(Body::empty()).unwrap())
    };
    let first = get(None).await.unwrap();
    let modified = first.headers()[header::LAST_MODIFIED]
        .to_str()
        .unwrap()
        .to_owned();
    let second = get(Some(modified)).await.unwrap();
    assert_eq!(second.status().as_u16(), 304);
    assert_eq!(
        second.headers()[header::CACHE_CONTROL],
        "public, max-age=31536000, immutable"
    );
}

#[tokio::test]
async fn each_page_allows_only_its_own_inline_scripts() {
    let dir = export(Some("index.html sha256-abc\ntask/index.html sha256-def\n"));
    let app = web::attach(api(), &dir).unwrap();
    for (path, expected) in [
        ("/", "script-src 'self' 'sha256-abc';"),
        ("/task/?id=x", "script-src 'self' 'sha256-def';"),
        ("/_next/static/a.js", "script-src 'self';"),
        ("/nope", "script-src 'self';"),
    ] {
        let request = Request::builder().uri(path).body(Body::empty()).unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let policy = response.headers()[header::CONTENT_SECURITY_POLICY]
            .to_str()
            .unwrap();
        assert!(policy.contains(expected), "{path}: {policy}");
    }
}

#[tokio::test]
async fn a_precompressed_file_is_sent_to_a_client_that_takes_it() {
    let dir = export(Some("index.html sha256-abc\n"));
    fs::write(dir.join("_next/static/a.js.gz"), "zipped").unwrap();
    let app = web::attach(api(), &dir).unwrap();
    let request = Request::builder()
        .uri("/_next/static/a.js")
        .header(header::ACCEPT_ENCODING, "gzip")
        .body(Body::empty())
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.headers()[header::CONTENT_ENCODING], "gzip");
    assert_eq!(response.headers()[header::VARY], "accept-encoding");
}

#[test]
fn a_bad_web_directory_fails_before_anything_listens() {
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_devflow-api"))
        .env("DEVFLOW_DATABASE_URL", "postgres://x:x@127.0.0.1:1/x")
        .env("DEVFLOW_API_PORT", "58799")
        .env("DEVFLOW_WEB_DIR", "no-such-directory")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&output.stdout);
    assert!(!output.status.success());
    assert!(log.contains("index.html is missing"), "{log}");
    assert!(!log.contains("listening"), "{log}");
}

#[tokio::test]
async fn a_task_link_keeps_its_query() {
    let (response, _) = call("GET", "/task?id=x").await;
    assert!(response.status().is_redirection());
    assert_eq!(value(&response, header::LOCATION.as_str()), "/task/?id=x");
    assert_eq!(call("GET", "/task/?id=x").await.1, "task page");
}

#[tokio::test]
async fn nothing_outside_the_export_is_served() {
    let (response, body) = call("GET", "/nope").await;
    assert_eq!(
        (response.status().as_u16(), body.as_str()),
        (404, "missing page")
    );
    for path in [
        "/..%2f..%2fCargo.toml",
        "/..%5c..%5cCargo.toml",
        "/task/..%2f..%2f..%2fCargo.toml",
    ] {
        let (response, body) = call("GET", path).await;
        assert_eq!(response.status().as_u16(), 404, "{path}");
        assert!(!body.contains("[package]"), "{path}");
    }
}

#[tokio::test]
async fn api_paths_never_fall_back_to_the_web_app() {
    for method in ["GET", "POST"] {
        for path in ["/api", "/api/v1/nope"] {
            let (response, body) = call(method, path).await;
            assert_eq!(response.status().as_u16(), 404, "{method} {path}");
            assert!(body.contains("\"not_found\""), "{method} {path}: {body}");
        }
    }
    assert_eq!(call("POST", "/").await.0.status().as_u16(), 405);
}

#[tokio::test]
async fn a_broken_export_is_refused() {
    let without_hashes = export(None);
    let error = web::attach(api(), &without_hashes).err().unwrap();
    assert!(error.to_string().contains("csp-hashes.txt"));
    let without_index = export(Some("index.html sha256-abc\n"));
    fs::remove_file(without_index.join("index.html")).unwrap();
    let error = web::attach(api(), &without_index).err().unwrap();
    assert!(error.to_string().contains("index.html"));
    for bad in [
        "index.html md5-abc",
        "index.html sha256-a'; script-src *",
        "index.html sha256-a b",
        "sha256-abc",
    ] {
        assert!(web::attach(api(), &export(Some(bad))).is_err(), "{bad}");
    }
}
