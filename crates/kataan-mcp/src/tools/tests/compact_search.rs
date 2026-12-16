use super::*;

#[test]
fn search_advertises_the_parser_contract() {
    let tools = list();
    let search = tools
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "search")
        .unwrap();
    let schema = &search["inputSchema"];
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(schema["properties"]["compact"]["default"], true);
    assert!(schema["properties"].get("type").is_some());
    assert!(schema["properties"].get("type_filter").is_none());
}

#[test]
fn compact_search_drops_only_aggregate_facets() {
    let dir = temp_vault();
    let vault = dir.path();
    json_result(
        vault,
        "create_document",
        json!({"type":"note", "title":"Window", "body":"pilot", "labels":["decision"]}),
    );
    for query in ["pilot", "", "absent"] {
        let search = |compact: Option<bool>| {
            let mut args = json!({"q":query,"facet":"decision","limit":1});
            if let Some(flag) = compact {
                args["compact"] = json!(flag);
            }
            json_result(vault, "search", args)
        };
        let default_page = search(None);
        let full = search(Some(false));
        let compact = search(Some(true));
        assert_eq!(default_page, compact);
        if query != "absent" {
            assert!(!full["facets"].as_array().unwrap().is_empty());
            assert_eq!(compact["results"][0]["id"], "notes/window");
        }
        let mut expected = full;
        expected.as_object_mut().unwrap().remove("facets").unwrap();
        assert_eq!(compact, expected);
    }
    for bad in [json!("yes"), Value::Null] {
        assert!(call(vault, "search", &json!({"compact":bad})).is_err());
    }
}

#[test]
fn five_hits_do_not_pay_for_facets_on_other_pages() {
    let dir = temp_vault();
    let vault = dir.path();
    for i in 0..6 {
        let mut labels = vec!["pilot".to_owned()];
        if i == 5 {
            labels.extend((0..100).map(|j| format!("category-{j}")));
        }
        json_result(
            vault,
            "create_document",
            json!({
                "type":"note", "title": format!("Sample {i}"), "body":"pilot",
                "labels": labels
            }),
        );
    }
    // Browse sorts by title; only Sample 5 carries the extra facets.
    let args = json!({"facet":"pilot", "limit":5});
    let page = call(vault, "search", &args).unwrap();
    let parsed: Value = serde_json::from_str(&page).unwrap();
    assert_eq!(parsed["results"].as_array().unwrap().len(), 5);
    assert!(!page.contains("category-"));
    assert!(
        page.len() < 3_500,
        "five-hit MCP payload: {} bytes",
        page.len()
    );
    let mut full = args;
    full["compact"] = json!(false);
    assert!(
        json_result(vault, "search", full)["facets"]
            .as_array()
            .unwrap()
            .len()
            >= 100
    );
}
