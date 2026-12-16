use super::*;

#[test]
fn minify_the_envelope_not_authored_whitespace() {
    let dir = temp_vault();
    let markdown = "  first  line\n\n    code\n";
    let created = json_result(
        dir.path(),
        "create_document",
        json!({
            "type":"note", "title":"Spacing", "body": markdown
        }),
    );
    let text = call(dir.path(), "get_document", &created).unwrap();
    let value: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(value["markdown"], markdown);
    assert_eq!(text, value.to_string());
}

#[test]
fn discovery_advertises_the_optional_selectors() {
    let catalogue = list();
    let schema = |name| {
        &catalogue
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()["inputSchema"]
    };
    for name in ["ontology", "subgraph"] {
        let input = schema(name);
        assert_eq!(input["additionalProperties"], false);
        assert!(input.get("required").is_none());
        assert_eq!(input["properties"]["summary"]["default"], false);
    }
    for key in ["predicate", "relationships_for"] {
        let field = &schema("ontology")["properties"][key];
        assert_eq!(field["type"], "string");
        assert!(field.get("default").is_none());
    }
}

#[test]
fn ontology_can_return_just_the_vocabulary_or_a_rule() {
    let dir = temp_vault();
    let ask = |args| json_result(dir.path(), "ontology", args);
    let full = ask(json!({}));
    let names = |key: &str, field: &str| {
        full[key]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry[field].clone())
            .collect::<Vec<_>>()
    };
    let summary = ask(json!({"summary":true}));
    assert_eq!(
        summary,
        json!({"types":names("types", "name"), "predicates":names("edges", "predicate")})
    );
    assert!(summary.to_string().len() < 500);
    let rule = ask(json!({"predicate":"derived_from"}));
    let edge = full["edges"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["predicate"] == "derived_from")
        .unwrap();
    assert_eq!(&rule, edge);
    assert_eq!(rule["inverse"], "derived");
    for bad in [
        json!({"predicate":"unknown"}),
        json!({"predicate":null}),
        json!({"relationships_for":null}),
        json!({"relationships_for":"note","predicate":"mentions"}),
        json!({"summary":true,"predicate":"mentions"}),
        json!({"relationships_for":"unknown"}),
        json!({"summary":"yes"}),
    ] {
        assert!(call(dir.path(), "ontology", &bad).is_err(), "{bad}");
    }
}

#[test]
fn relationship_rules_match_both_endpoints_inheritance_and_wildcards() {
    let dir = temp_vault();
    let path = dir.path().join("type/note.toml");
    let note = std::fs::read_to_string(&path).unwrap();
    std::fs::write(path, format!("extends = \"project\"\n{note}")).unwrap();
    let rules = json_result(dir.path(), "ontology", json!({"relationships_for":"note"}));
    let has = |name| {
        rules["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["predicate"] == name)
    };
    assert!(has("related_to"));
    assert!(has("subproject_of"));
    assert!(!has("subtopic_of"));
    let example = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault");
    for kind in ["raw", "note"] {
        let rules = json_result(&example, "ontology", json!({"relationships_for":kind}));
        assert_eq!(rules["edges"][0]["predicate"], "derived_from");
    }
}

#[test]
fn counts_do_not_lift_the_default_export_guard() {
    let dir = temp_vault();
    let root = dir.path();
    for i in 0..201 {
        std::fs::write(root.join(format!("notes/{i}.md")), "body").unwrap();
        std::fs::write(
            root.join(format!("notes/{i}.toml")),
            format!("type = \"note\"\nmarkdown = \"{i}.md\"\n"),
        )
        .unwrap();
    }
    let args = json!({"types":["note"]});
    let error = call(root, "subgraph", &args).unwrap_err();
    assert!(error.to_string().contains("limit of 200"), "{error}");
    let counts = json_result(root, "subgraph", json!({"types":["note"],"summary":true}));
    // The notes folder itself is a note.
    assert_eq!(counts, json!({"node_count":202,"link_count":0}));
}

#[test]
fn graph_summary_counts_the_filtered_export_without_returning_documents() {
    let vault = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault");
    for (filters, links) in [
        (json!({}), 1),
        (json!({"types":["raw"]}), 0),
        (json!({"predicates":["unknown"]}), 0),
    ] {
        let graph = json_result(&vault, "subgraph", filters.clone());
        let mut args = filters;
        args["summary"] = json!(true);
        let summary = json_result(&vault, "subgraph", args);
        assert_eq!(
            summary,
            json!({"node_count":graph["nodes"].as_array().unwrap().len(), "link_count":links})
        );
        assert_eq!(graph["links"].as_array().unwrap().len(), links);
    }
    for summary in [false, true] {
        let error = call(&vault, "subgraph", &json!({"summary":summary,"limit":1})).unwrap_err();
        assert!(error.to_string().contains("nodes"));
    }
}
