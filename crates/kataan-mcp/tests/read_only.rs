use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

#[test]
fn invalid_vault_cannot_serve_cached_results() {
    let tmp = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_kataan-mcp"))
        .arg("--vault")
        .arg(tmp.path().join("missing"))
        .arg("--read-only")
        .env("XDG_CACHE_HOME", tmp.path())
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("failed to load vault"));
}

#[test]
fn read_only_rejects_an_in_vault_cache_before_creating_it() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let cache = root.join("not-created");
    let output = Command::new(env!("CARGO_BIN_EXE_kataan-mcp"))
        .arg("--vault")
        .arg(&root)
        .arg("--read-only")
        .env("XDG_CACHE_HOME", &cache)
        .output()
        .unwrap();
    assert!(!cache.exists());
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("XDG_CACHE_HOME"));
}

#[cfg(unix)]
#[test]
fn read_only_must_not_follow_cache_links_back_into_the_vault() {
    use std::{fs, os::unix::fs::symlink};
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_kataan-mcp"))
            .arg("--vault")
            .arg(&root)
            .arg("--read-only")
            .env("XDG_CACHE_HOME", tmp.path())
            .output()
            .unwrap()
    };
    assert!(run().status.success());
    let index = fs::read_dir(tmp.path().join("kataan/search"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("search.sqlite");
    fs::remove_file(&index).unwrap();
    let target = root.join("cache");
    symlink(&target, &index).unwrap();
    let output = run();
    assert!(
        !target.exists(),
        "SQLite followed a dangling link into the vault"
    );
    assert!(!output.status.success());
    fs::remove_file(&index).unwrap();
    fs::write(&target, b"").unwrap();
    fs::hard_link(&target, &index).unwrap();
    assert!(!run().status.success());
    assert_eq!(fs::metadata(target).unwrap().len(), 0);
}

#[test]
fn read_only_dispatch_refuses_even_unadvertised_mutations() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_kataan-mcp"))
        .arg("--vault")
        .arg(&root)
        .arg("--read-only")
        .env("XDG_CACHE_HOME", tmp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let writes = [
        "create_document",
        "update_document",
        "add_edge",
        "remove_edge",
        "replace_edges_for_predicate",
    ];
    let mut stdin = child.stdin.take().unwrap();
    writeln!(
        stdin,
        "{}",
        json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})
    )
    .unwrap();
    for (i, name) in std::iter::once("list_folders").chain(writes).enumerate() {
        let args = if name == "create_document" {
            json!({"type":"note","title":"Forbidden","body":"no"})
        } else {
            json!({})
        };
        writeln!(stdin,"{}",json!({"jsonrpc":"2.0","id":i+2,"method":"tools/call","params":{"name":name,"arguments":args}})).unwrap();
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let replies: Vec<Value> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let tools = replies[0]["result"]["tools"].as_array().unwrap();
    assert!(tools.iter().any(|t| t["name"] == "list_folders"));
    assert!(!tools
        .iter()
        .any(|t| writes.contains(&t["name"].as_str().unwrap())));
    assert_eq!(replies[1]["result"]["isError"], false);
    assert_eq!(replies.len(), writes.len() + 2);
    for response in &replies[2..] {
        assert_eq!(response["result"]["isError"], true);
        assert!(response["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("read-only"));
    }
    assert!(!root.join("notes/forbidden.md").exists());
}
