use super::*;

const SIGNED_DATES: &[&str] = &[
    "+026-01-01",
    "-026-01-01",
    "2026-+1-01",
    "2026--1-01",
    "2026-01-+1",
    "2026-01--1",
];

#[tokio::test]
async fn signed_dates_in_bounds_and_writes_are_bad_requests() {
    let root = test_vault();
    let app = test_app(&root);
    let created = json_request(
        app.clone(), "POST", "/api/documents",
        serde_json::json!({"type": "note", "title": "Dated", "body": "valid", "occurred_at": "2024-02-29"}),
    ).await;
    assert_eq!(created.status(), StatusCode::CREATED);

    for date in SIGNED_DATES {
        for bound in ["after", "before"] {
            let encoded = date.replace('+', "%2B");
            let response = request(
                app.clone(),
                "GET",
                &format!("/api/documents?{bound}={encoded}"),
            )
            .await;
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{bound}={date}");
        }
        for (method, uri) in [
            ("POST", "/api/documents"),
            ("PATCH", "/api/documents/notes/dated"),
        ] {
            // Exercise the date validator, not rejection of create-only PATCH keys.
            let payload = if method == "POST" {
                serde_json::json!({"type":"note", "title":"Invalid", "body":"invalid", "occurred_at":date})
            } else {
                serde_json::json!({"body":"invalid", "occurred_at":date})
            };
            let response = json_request(app.clone(), method, uri, payload).await;
            assert_eq!(
                response.status(),
                StatusCode::BAD_REQUEST,
                "{method} {date}"
            );
        }
    }
    let response = request(app.clone(), "GET", "/api/documents/notes/dated").await;
    let document: serde_json::Value = json_response(response).await;
    assert_eq!(document["metadata"]["occurred_at"], "2024-02-29");
    assert_eq!(document["markdown"], "valid");
    let response = request(
        app,
        "GET",
        "/api/documents?after=2024-02-29&before=2024-02-29&order=occurred_at",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listing: serde_json::Value = json_response(response).await;
    assert_eq!(listing["documents"].as_array().unwrap().len(), 1);
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn stored_signed_dates_do_not_panic_when_filtered_or_sorted() {
    let root = test_vault();
    for (index, date) in SIGNED_DATES.iter().enumerate() {
        let slug = format!("signed-{index}");
        fs::write(root.join(format!("notes/{slug}.md")), "# Hand authored\n").unwrap();
        fs::write(
            root.join(format!("notes/{slug}.toml")),
            format!("type = \"note\"\nmarkdown = \"{slug}.md\"\noccurred_at = \"{date}\"\n"),
        )
        .unwrap();
    }
    let app = test_app(&root);
    let response = request(app.clone(), "GET", "/api/documents?order=occurred_at").await;
    assert_eq!(response.status(), StatusCode::OK);
    let listing: serde_json::Value = json_response(response).await;
    for index in 0..SIGNED_DATES.len() {
        assert!(listing["documents"]
            .as_array()
            .unwrap()
            .iter()
            .any(|doc| doc["id"] == format!("notes/signed-{index}")));
    }
    let response = request(
        app,
        "GET",
        "/api/documents?after=0000-01-01&order=occurred_at",
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let listing: serde_json::Value = json_response(response).await;
    assert!(
        listing["documents"].as_array().unwrap().is_empty(),
        "invalid stored dates must not satisfy a bound"
    );
    fs::remove_dir_all(root).unwrap();
}

/// The list pane orders by these, so each must be comparable as-is: offsets
/// resolved to UTC, a day left a day, a bad `updated_at` falling through to
/// `created_at` rather than hiding it, and a document with neither dated by the later of its two
/// files' mtimes, as a plain file is by its own.
#[tokio::test]
async fn folder_entries_carry_a_normalised_modified_at() {
    let root = test_vault();
    let documents = [
        (
            "offset",
            "updated_at = \"2026-03-01T10:00:00+02:00\"\ncreated_at = \"2020-01-01\"\n",
        ),
        (
            "malformed",
            "updated_at = \"last tuesday\"\ncreated_at = \"2025-05-05\"\n",
        ),
        ("undated", ""),
    ];
    for (slug, dates) in documents {
        fs::write(root.join(format!("notes/{slug}.md")), "# Note\n").unwrap();
        fs::write(
            root.join(format!("notes/{slug}.toml")),
            format!("type = \"note\"\nmarkdown = \"{slug}.md\"\n{dates}"),
        )
        .unwrap();
    }
    let set_mtime = |path: &str, seconds: u64| {
        fs::File::options()
            .write(true)
            .open(root.join(path))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds))
            .unwrap();
    };
    // The sidecar is the later of the two, so it is the one that counts.
    set_mtime("notes/undated.md", 1_000_000_000);
    set_mtime("notes/undated.toml", 1_100_000_000);
    fs::write(root.join("notes/attachment.txt"), "plain\n").unwrap();
    set_mtime("notes/attachment.txt", 1_000_000_000);

    let response = request(test_app(&root), "GET", "/api/folders/notes").await;
    assert_eq!(response.status(), StatusCode::OK);
    let body: serde_json::Value = json_response(response).await;
    let modified_at = |kind: &str, key: &str, value: &str| {
        body[kind]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry[key] == value)
            .unwrap_or_else(|| panic!("{kind} has no {value}"))["modified_at"]
            .clone()
    };
    assert_eq!(
        modified_at("documents", "slug", "offset"),
        "2026-03-01T08:00:00Z"
    );
    assert_eq!(modified_at("documents", "slug", "malformed"), "2025-05-05");
    assert_eq!(
        modified_at("documents", "slug", "undated"),
        "2004-11-09T11:33:20Z"
    );
    assert_eq!(
        modified_at("files", "name", "attachment.txt"),
        "2001-09-09T01:46:40Z"
    );
    fs::remove_dir_all(root).unwrap();
}
