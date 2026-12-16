use super::*;
use serde_json::Value;

async fn status(app: &Router) -> Value {
    json_response(request(app.clone(), "GET", "/api/search/status").await).await
}

#[tokio::test]
async fn status_does_not_create_or_repair_the_cache() {
    let root = test_vault();
    let app = test_app(&root);
    let index = kataan_search::SearchIndex::at_default_path(&root);
    assert_eq!(status(&app).await["state"], "missing");
    assert!(!index.path().exists());
    fs::create_dir_all(index.path().parent().unwrap()).unwrap();
    fs::write(index.path(), b"broken cache").unwrap();
    let response = request(app.clone(), "GET", "/api/search/status").await;
    assert_eq!(response.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(fs::read(index.path()).unwrap(), b"broken cache");
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(status(&app).await["state"], "indexed");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn freshness_does_not_confuse_a_cache_with_a_verified_index() {
    let root = test_vault();
    let app = test_app(&root);
    assert_eq!(status(&app).await["state"], "missing");
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    let active = status(&app).await;
    assert_eq!(active["state"], "indexed");
    assert!(active["last_indexed_at"].is_string());
    let restarted = test_app(&root);
    let prior = status(&restarted).await;
    assert_eq!(prior["state"], "unverified");
    assert_eq!(prior["action"], "reindex");
    assert_eq!(prior["last_indexed_at"], active["last_indexed_at"]);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn incremental_writes_do_not_certify_an_unrelated_change() {
    let root = test_vault();
    let state = AppState::new(root.clone()).unwrap();
    let app = router(state.clone());
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    state.freshness.changed();
    let response = json_request(
        app.clone(),
        "POST",
        "/api/documents",
        serde_json::json!({"type":"note","title":"Incremental","body":"quince"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let page: Value =
        json_response(request(app.clone(), "GET", "/api/search?q=quince").await).await;
    assert_eq!(page["results"][0]["id"], "notes/incremental");
    assert_eq!(status(&app).await["state"], "stale");
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(status(&app).await["state"], "indexed");
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn reindex_reads_external_metadata_without_waiting_for_a_watcher() {
    let root = test_vault();
    let app = test_app(&root);
    fs::write(root.join("notes/fresh.md"), "# New").unwrap();
    fs::write(
        root.join("notes/fresh.toml"),
        "type = \"note\"\nmarkdown = \"fresh.md\"\naliases = [\"tamarind\"]\n",
    )
    .unwrap();
    assert_eq!(
        request(app.clone(), "POST", "/api/search/reindex")
            .await
            .status(),
        StatusCode::OK
    );
    let page: Value = json_response(request(app, "GET", "/api/search?q=tamarind").await).await;
    assert_eq!(page["results"][0]["id"], "notes/fresh");
    fs::remove_dir_all(root).unwrap();
}
