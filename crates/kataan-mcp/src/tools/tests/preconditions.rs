use super::*;
use std::fs;

fn create(vault: &Path) {
    json_result(
        vault,
        "create_document",
        json!({"type":"note","title":"Window","body":"pilot"}),
    );
}

#[test]
fn write_schemas_close_the_outer_object_not_the_custom_fields_map() {
    let catalogue = list();
    for name in ["create_document", "update_document"] {
        let tool = catalogue
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap();
        let schema = &tool["inputSchema"];
        assert_eq!(schema["additionalProperties"], false, "{name}");
        assert_ne!(
            schema["properties"]["fields"]["additionalProperties"],
            false
        );
        if name == "update_document" {
            assert_eq!(schema["required"], json!(["id"]));
            assert_eq!(schema["properties"]["expected_revision"]["type"], "string");
        }
    }
}

#[test]
fn misspelt_writes_never_touch_the_pair() {
    let dir = temp_vault();
    let vault = dir.path();
    let bad = json!({"type":"note","title":"Window","body":"pilot","lables":["important"]});
    assert!(call(vault, "create_document", &bad).is_err());
    assert!(!vault.join("notes/window.md").exists());
    assert!(!vault.join("notes/window.toml").exists());
    create(vault);
    let before = fs::read(vault.join("notes/window.toml")).unwrap();
    for edit in [
        json!({"id":"notes/window","boddy":"oops"}),
        json!({"id":"notes/window","body":"oops","expected_update_at":""}),
        json!({"id":"notes/window","expected_revision":null,"body":"oops"}),
    ] {
        assert!(call(vault, "update_document", &edit).is_err(), "{edit}");
    }
    assert_eq!(fs::read(vault.join("notes/window.toml")).unwrap(), before);
    assert_eq!(
        fs::read_to_string(vault.join("notes/window.md")).unwrap(),
        "pilot"
    );
}

#[test]
fn revisions_guard_both_files_even_without_a_timestamp() {
    let dir = temp_vault();
    let vault = dir.path();
    create(vault);
    let md = vault.join("notes/window.md");
    let toml = vault.join("notes/window.toml");
    fs::write(&toml, "type = \"note\"\nmarkdown = \"window.md\"\n").unwrap();
    let get = || json_result(vault, "get_document", json!({"id":"notes/window"}));
    for path in [&md, &toml] {
        let read = get();
        let token = read["revision"]
            .as_str()
            .expect("get_document must include revision");
        assert!(read["metadata"]["updated_at"].is_null());
        let changed = fs::read_to_string(path).unwrap() + "\n# human edit\n";
        fs::write(path, changed).unwrap();
        let snapshot = || (fs::read(&md).unwrap(), fs::read(&toml).unwrap());
        let before = snapshot();
        let stale = json!({
            "id":"notes/window", "expected_revision":token, "expected_updated_at":"",
            "body":"stale", "labels":["stale"]
        });
        let err = call(vault, "update_document", &stale).unwrap_err();
        assert!(err.to_string().contains("changed"), "{err}");
        assert_eq!(snapshot(), before);
    }
    json_result(
        vault,
        "update_document",
        json!({"id":"notes/window","expected_revision":get()["revision"],"body":"fresh"}),
    );
    assert_eq!(get()["markdown"], "fresh");
}
