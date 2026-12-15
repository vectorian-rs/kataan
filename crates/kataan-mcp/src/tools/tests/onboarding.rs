use super::*;

/// Run the onboarding query against the checked-in example, not a fresh
/// init: the two can drift even while every generated test vault validates.
#[test]
fn example_vault_answers_the_source_question_in_one_call() {
    let vault = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/vault");
    let report = kataan_core::validate::validate(&vault).unwrap();
    assert!(report.is_ok(), "{report:?}");
    // Run the literal example so editing only the guide can break this test.
    let guide = include_str!("../../../../../docs/kataan-agent-guide.md");
    let query = guide
        .lines()
        .find_map(|line| line.strip_prefix("documents(")?.strip_suffix(')'))
        .expect("quickstart documents call");
    let page = json_result(&vault, "documents", serde_json::from_str(query).unwrap());
    assert_eq!(page["total"], 1);
    let note = &page["documents"][0];
    assert_eq!(note["id"], "projects/release-window");
    assert!(note["markdown"].as_str().unwrap().contains("Tuesday"));
}
