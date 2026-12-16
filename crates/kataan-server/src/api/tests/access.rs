use super::*;
use serde_json::{json, Value};

#[tokio::test]
async fn read_only_blocks_all_vault_writes_but_keeps_diagnostics_and_reads() {
    let root = test_vault();
    let mut state = AppState::new(root.clone()).unwrap();
    state.read_only = true;
    let app = router(state);
    for (method, path) in [
        ("POST", "/api/documents"),
        ("PATCH", "/api/documents/notes"),
        ("POST", "/api/edges"),
        ("PUT", "/api/edges"),
        ("DELETE", "/api/edges"),
        ("POST", "/api/rebuild-indexes"),
    ] {
        let response = json_request(
            app.clone(),
            method,
            path,
            json!({"type":"note","title":"Forbidden","body":"no"}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN, "{method} {path}");
    }
    assert!(!root.join("notes/forbidden.md").exists());
    assert_eq!(
        request(app.clone(), "GET", "/api/documents/notes")
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    for path in [
        "/api/search?compact=true",
        "/api/ontology?summary=true",
        "/api/ontology?predicate=derived_from",
        "/api/ontology?relationships_for=note",
        "/api/graph/subgraph?summary=true",
    ] {
        assert_eq!(
            request(app.clone(), "GET", path).await.status(),
            StatusCode::OK,
            "{path}"
        );
    }
    let health: Value = json_response(request(app.clone(), "GET", "/api/health").await).await;
    assert!(health["last_validation_ok"].is_null());
    fs::write(root.join("notes/broken.toml"), "invalid = ").unwrap();
    fs::write(root.join("notes/broken.md"), "body").unwrap();
    let report: Value = json_response(request(app.clone(), "POST", "/api/validate").await).await;
    assert_eq!(report["ok"], false);
    let health: Value = json_response(request(app, "GET", "/api/health").await).await;
    assert_eq!(health["read_only"], true);
    assert_eq!(health["loaded"], true);
    assert_eq!(health["last_validation_ok"], false);
    fs::remove_dir_all(root).unwrap();
}
