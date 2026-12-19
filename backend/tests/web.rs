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
    let app = web::attach(api(), &export(Some("sha256-abc\n"))).unwrap();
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
    let without_index = export(Some("sha256-abc\n"));
    fs::remove_file(without_index.join("index.html")).unwrap();
    let error = web::attach(api(), &without_index).err().unwrap();
    assert!(error.to_string().contains("index.html"));
    for bad in ["md5-abc", "sha256-a'; script-src *", "sha256-a b"] {
        assert!(web::attach(api(), &export(Some(bad))).is_err(), "{bad}");
    }
}
