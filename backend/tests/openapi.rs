//! `docs/openapi.json` is generated from the handlers and must not drift from them.
//! Regenerate it: `DEVFLOW_WRITE_OPENAPI=1 cargo test --test openapi`
use devflow_api::http;

#[test]
fn the_committed_openapi_document_matches_the_code() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../docs/openapi.json");
    let generated = http::openapi().to_pretty_json().unwrap() + "\n";
    if std::env::var_os("DEVFLOW_WRITE_OPENAPI").is_some() {
        std::fs::write(path, &generated).unwrap();
    }
    let committed = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        committed.replace("\r\n", "\n") == generated,
        "docs/openapi.json is out of date; see this file's header"
    );
}

#[test]
fn every_operation_is_documented_with_its_authentication() {
    let document = serde_json::to_value(http::openapi()).unwrap();
    let mut found = Vec::new();
    for (path, item) in document["paths"].as_object().unwrap() {
        for (method, operation) in item.as_object().unwrap() {
            // An operation without its own list inherits the document's; `[{}]` asks for nothing.
            let open = operation["security"] == serde_json::json!([{}]);
            found.push(format!(
                "{method} {path}{}",
                if open { " open" } else { "" }
            ));
        }
    }
    found.sort();
    assert_eq!(
        found,
        [
            "delete /api/v1/files/{file_id}",
            "delete /api/v1/session",
            "delete /api/v1/tokens/{token_id}",
            "get /api/v1/files",
            "get /api/v1/tasks",
            "get /api/v1/tasks/{task_id}",
            "get /api/v1/tasks/{task_id}/events",
            "get /api/v1/tokens",
            "get /healthz open",
            "get /readyz open",
            "post /api/v1/files",
            "post /api/v1/native/codes",
            "post /api/v1/native/token open",
            "post /api/v1/session open",
            "post /api/v1/tasks",
            "post /api/v1/tasks/{task_id}/approval",
            "post /api/v1/tasks/{task_id}/cancel",
            "post /api/v1/tasks/{task_id}/retry",
            "post /api/v1/tokens",
        ]
    );
}

#[test]
fn operation_ids_are_unique() {
    let document = serde_json::to_value(http::openapi()).unwrap();
    let mut seen = std::collections::HashSet::new();
    for item in document["paths"].as_object().unwrap().values() {
        for operation in item.as_object().unwrap().values() {
            let id = operation["operationId"].as_str().unwrap();
            assert!(seen.insert(id.to_owned()), "{id} is used twice");
        }
    }
}
