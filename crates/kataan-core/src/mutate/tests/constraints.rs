use super::*;
use std::fs;

fn report(root: &Path, code: &str) -> Vec<String> {
    crate::validate::validate(root)
        .unwrap()
        .diagnostics
        .into_iter()
        .filter(|d| d.code == code)
        .map(|d| d.message)
        .collect()
}

#[test]
fn required_unless_checks_presence_in_the_resulting_record() {
    let root = temp_vault("conditional");
    let id = create_document(&root, note("History", "original")).unwrap();
    with_note_schema(
        &root,
        r#"[nodes.note.fields]
period = { type = "interval" }
confirmed_at = { type = "instant", required_unless = "period.to" }
"#,
    );
    assert!(report(&root, "missing-required-field")
        .iter()
        .any(|m| m.contains("confirmed_at")));
    let loaded = crate::vault::LoadedVault::load(&root).unwrap();
    let schema = crate::schema::schema_response("note", Some(&loaded)).unwrap();
    assert!(schema.toml_template.contains("confirmed_at ="));
    let mut request = note("Open", "body");
    let mut period = toml::Table::new();
    period.insert("from".into(), "2025-01-01".into());
    request.extra.insert("period".into(), period.clone().into());
    let error = create_document(&root, request.clone()).unwrap_err();
    assert!(error.to_string().contains("confirmed_at"));
    assert!(!root.join("notes/open.md").exists());
    request
        .extra
        .insert("confirmed_at".into(), "2025-01-02T00:00:00Z".into());
    let open = create_document(&root, request).unwrap();
    let sidecar = root.join(open.toml_path());
    let before = fs::read(&sidecar).unwrap();
    let clear = DocumentPatch {
        fields: BTreeMap::from([("confirmed_at".into(), None)]),
        ..Default::default()
    };
    assert!(update_document(&root, &open, None, clear)
        .unwrap_err()
        .to_string()
        .contains("missing-required-field"));
    assert_eq!(fs::read(sidecar).unwrap(), before);
    let patch = |period: toml::Table| DocumentPatch {
        fields: BTreeMap::from([("period".into(), Some(period.into()))]),
        ..Default::default()
    };
    let mut closed = period.clone();
    closed.insert("to".into(), "2026-01-01".into());
    update_document(&root, &id, None, patch(closed)).unwrap();
    assert!(report(&root, "missing-required-field").is_empty());
    let err = update_document(&root, &id, Some("wrong".into()), patch(period)).unwrap_err();
    assert!(err.to_string().contains("missing-required-field"));
    assert_eq!(
        fs::read_to_string(root.join(id.markdown_path())).unwrap(),
        "original"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unique_compares_array_elements_across_ids_including_folder_indexes() {
    let root = temp_vault("unique");
    let named = |title: &str, alias: &str| NewDocument {
        aliases: vec![title.into(), alias.into()],
        ..note(title, "body")
    };
    let a = create_document(&root, named("First", "Shared")).unwrap();
    let b = create_document(&root, named("Second", "Shared")).unwrap();
    with_note_schema(
        &root,
        r#"[nodes.note.fields]
aliases = {type="array",items="string",unique=true}
serial = {type="integer",unique=true}
"#,
    );
    let errors = report(&root, "duplicate-unique-field");
    assert!(errors
        .iter()
        .any(|e| e.contains(a.as_str()) && e.contains(b.as_str()) && e.contains("aliases")));
    let patch = |alias: &str| DocumentPatch {
        aliases: Some(vec![alias.into()]),
        ..Default::default()
    };
    update_document(&root, &b, None, patch("shared")).unwrap();
    update_document(&root, &a, None, patch("Shared")).unwrap();
    assert!(report(&root, "duplicate-unique-field").is_empty());
    let folder = CanonicalId::parse("notes").unwrap();
    update_document(&root, &folder, None, patch("Folder")).unwrap();
    assert!(update_document(&root, &folder, None, patch("Shared"))
        .unwrap_err()
        .to_string()
        .contains("duplicate-unique-field"));
    create_document(&root, named("Twice", "Twice")).unwrap();
    let mut other = named("Project", "Shared");
    other.r#type = "project".into();
    create_document(&root, other).unwrap();
    assert!(report(&root, "duplicate-unique-field").is_empty());
    for alias in ["Shared", "Folder"] {
        let err = create_document(&root, named("Third", alias)).unwrap_err();
        assert!(err.to_string().contains("duplicate-unique-field"));
        assert!(update_document(&root, &b, Some("bad".into()), patch(alias)).is_err());
    }
    let mut n = named("Third", "new");
    n.extra.insert("serial".into(), 42.into());
    create_document(&root, n.clone()).unwrap();
    n.title = "Fourth".into();
    n.aliases.clear();
    assert!(create_document(&root, n)
        .unwrap_err()
        .to_string()
        .contains("serial"));
    assert_eq!(
        fs::read_to_string(root.join(b.markdown_path())).unwrap(),
        "body"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn invalid_constraint_declarations_are_not_silent() {
    let root = temp_vault("bad-constraints");
    with_note_schema(
        &root,
        r#"[nodes.note.fields]
period = { type="interval", unique=true }
check = {type="string",required_unless="period.typo"}
details = {type="table",fields={id={type="string",unique=true}}}
"#,
    );
    let issues = report(&root, "invalid-ontology-entry");
    for field in ["period", "check", "details.id"] {
        assert!(issues.iter().any(|m| m.contains(field)), "{issues:?}");
    }
    assert!(create_document(&root, note("Bad", "body")).is_err());
    fs::remove_dir_all(root).unwrap();
}
