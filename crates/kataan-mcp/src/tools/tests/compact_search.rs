use super::*;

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
        let mut args = json!({"q":query, "facet":"decision", "limit":1});
        let mut full = json_result(vault, "search", args.clone());
        args["compact"] = json!(false);
        assert_eq!(json_result(vault, "search", args.clone()), full);
        let counts = full.as_object_mut().unwrap().remove("facets").unwrap();
        if query != "absent" {
            assert!(!counts.as_array().unwrap().is_empty());
            assert_eq!(full["results"][0]["id"], "notes/window");
        }
        args["compact"] = json!(true);
        assert_eq!(json_result(vault, "search", args), full);
    }
    assert!(call(vault, "search", &json!({"compact":"yes"})).is_err());
}
