use std::collections::HashMap;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use devflow_api::config::{Environment, Settings, SettingsError};
use devflow_api::{db, http};
use http_body_util::BodyExt;
use tower::ServiceExt;

const URL: &str = "postgres://devflow:local_only@127.0.0.1:5432/devflow";
/// Nothing listens on port 1, so every connection attempt fails.
const DOWN: &str = "postgres://devflow:do_not_leak@127.0.0.1:1/devflow";

fn settings(vars: &[(&str, &str)]) -> Result<Settings, SettingsError> {
    let vars: HashMap<_, _> = vars.iter().copied().collect();
    Settings::from_lookup(|name| vars.get(name).map(|value| value.to_string()))
}

fn error(vars: &[(&str, &str)]) -> String {
    settings(vars)
        .err()
        .expect("settings must be rejected")
        .to_string()
}

#[test]
fn database_url_is_required() {
    assert!(error(&[]).contains("DEVFLOW_DATABASE_URL"));
}

#[test]
fn non_postgres_url_is_rejected_without_leaking_it() {
    let message = error(&[("DEVFLOW_DATABASE_URL", "mysql://u:do_not_leak@localhost/d")]);
    assert!(message.contains("DEVFLOW_DATABASE_URL"));
    assert!(!message.contains("do_not_leak"));
}

#[test]
fn defaults_and_explicit_values() {
    let settings = settings(&[
        ("DEVFLOW_DATABASE_URL", URL),
        ("DEVFLOW_ENV", "ci"),
        ("DEVFLOW_API_PORT", "8123"),
    ])
    .unwrap();
    assert_eq!(settings.environment, Environment::Ci);
    assert_eq!(settings.api_host, "127.0.0.1");
    assert_eq!(settings.api_port, 8123);
    assert!(!settings.json_logs);
}

#[test]
fn invalid_values_name_the_variable() {
    for (name, value) in [
        ("DEVFLOW_ENV", "staging"),
        ("DEVFLOW_LOG_LEVEL", "LOUD"),
        ("DEVFLOW_LOG_FORMAT", "xml"),
        ("DEVFLOW_API_PORT", "0"),
        ("DEVFLOW_SUBMIT_LIMIT_PER_MINUTE", "0"),
        ("DEVFLOW_STREAM_LIFETIME_SECONDS", "forever"),
    ] {
        assert!(error(&[("DEVFLOW_DATABASE_URL", URL), (name, value)]).contains(name));
    }
}

#[test]
fn production_requires_json_logs() {
    let message = error(&[("DEVFLOW_DATABASE_URL", URL), ("DEVFLOW_ENV", "production")]);
    assert!(message.contains("DEVFLOW_LOG_FORMAT"));
}

#[test]
fn readiness_needs_exactly_the_expected_successful_migrations() {
    assert!(db::migrations_are_current(&[(1, true)], &[1]));
    assert!(!db::migrations_are_current(&[], &[1]));
    assert!(!db::migrations_are_current(&[(1, false)], &[1]));
    assert!(!db::migrations_are_current(&[(1, true)], &[1, 2]));
    assert!(!db::migrations_are_current(&[(1, true), (9, true)], &[1]));
}

async fn get(path: &str) -> (StatusCode, String) {
    let router = http::router(db::pool(DOWN).unwrap());
    let request = Request::get(path).body(Body::empty()).unwrap();
    let response = router.oneshot(request).await.unwrap();
    let status = response.status();
    let body = response.into_body().collect().await.unwrap().to_bytes();
    (status, String::from_utf8(body.to_vec()).unwrap())
}

#[tokio::test]
async fn liveness_does_not_need_the_database() {
    assert_eq!(
        get("/healthz").await,
        (StatusCode::OK, r#"{"status":"ok"}"#.into())
    );
}

#[tokio::test]
async fn readiness_fails_closed_without_disclosing_details() {
    let expected = (
        StatusCode::SERVICE_UNAVAILABLE,
        r#"{"status":"degraded"}"#.into(),
    );
    assert_eq!(get("/readyz").await, expected);
}

#[test]
fn the_web_app_is_served_only_when_a_directory_is_set() {
    let url = ("DEVFLOW_DATABASE_URL", URL);
    assert!(settings(&[url]).unwrap().web_dir.is_none());
    assert!(
        settings(&[url, ("DEVFLOW_WEB_DIR", "")])
            .unwrap()
            .web_dir
            .is_none()
    );
    let set = settings(&[url, ("DEVFLOW_WEB_DIR", "/srv/web")]).unwrap();
    assert_eq!(set.web_dir.unwrap().to_str(), Some("/srv/web"));
}
