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
    assert_eq!(schema["properties"]["compact"]["default"], false);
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
        assert_eq!(default_page, full);
        if query != "absent" {
            assert!(!full["facets"].as_array().unwrap().is_empty());
            assert_eq!(compact["results"][0]["id"], "notes/window");
        }
        let mut expected = full;
        expected.as_object_mut().unwrap().remove("facets").unwrap();
        assert_eq!(compact, expected);
    }
    assert!(call(vault, "search", &json!({"compact":"yes"})).is_err());
}
