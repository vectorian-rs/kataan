use super::*;

#[test]
fn bad_filters_cannot_turn_into_whole_vault_listings() {
    let dir = temp_vault();
    for (tool, args) in [
        ("documents", json!({"types":["note"]})),
        ("documents", json!({"ids":[]})),
        ("documents", json!({"predicate":"derived"})),
        ("documents", json!({"direction":"in"})),
        ("documents", json!({"limit":0})),
        ("search", json!({"limit":0})),
        ("search", json!({"compcat":true})),
        ("search", json!({"query":"missing"})),
        ("ontology", json!({"type":"note"})),
    ] {
        assert!(
            call(dir.path(), tool, &args).is_err(),
            "{tool} accepted {args}"
        );
    }
}

#[test]
fn prefixes_are_literal_and_include_the_exact_document() {
    let dir = temp_vault();
    let vault = dir.path();
    json_result(
        vault,
        "create_document",
        json!({"type":"note","title":"Window","body":"pilot"}),
    );
    for tool in ["documents", "search"] {
        let ids = |prefix: &str| {
            let page = json_result(vault, tool, json!({"path_prefix":prefix}));
            page[if tool == "search" {
                "results"
            } else {
                "documents"
            }]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].clone())
            .collect::<Vec<_>>()
        };
        assert!(ids("no_es").is_empty(), "{tool}");
        assert!(ids("no%es").is_empty());
        assert_eq!(ids("notes/window"), [json!("notes/window")]);
        assert_eq!(ids("notes/"), ids("notes"));
    }
}

#[test]
fn folders_distinguish_absent_documents_and_unindexed_directories() {
    let dir = temp_vault();
    let vault = dir.path();
    json_result(
        vault,
        "create_document",
        json!({"type":"note","title":"Window","body":"pilot"}),
    );
    for id in ["notes/window", "notes/missing", "code/missing"] {
        assert!(
            call(vault, "get_folder", &json!({"id":id})).is_err(),
            "{id}"
        );
    }
    std::fs::create_dir_all(vault.join("code/empty")).unwrap();
    let code = json_result(vault, "get_folder", json!({"id":"code"}));
    assert!(code["folders"]
        .as_array()
        .unwrap()
        .contains(&json!("code/empty")));
    assert_eq!(
        json_result(vault, "get_folder", json!({"id":"code/empty"}))["folders"],
        json!([])
    );
}
