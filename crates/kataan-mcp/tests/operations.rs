//! Real, persistent stdio session with its own derived cache.
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, ChildStdout, Command, Stdio},
};

struct Session {
    child: Child,
    output: BufReader<ChildStdout>,
}
impl Session {
    fn new(root: &Path, read_only: bool) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_kataan-mcp"));
        if read_only {
            cmd.arg("--read-only");
        }
        let mut child = cmd
            .arg("--vault")
            .arg(root)
            .env("XDG_CACHE_HOME", root.parent().unwrap())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self { child, output }
    }
    fn request(&mut self, method: &str, params: Value) -> Value {
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":method,"params":params})
        )
        .unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()["result"].take()
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        let r = self.request("tools/call", json!({"name":name,"arguments":args}));
        assert_eq!(r["isError"], false, "{name}: {r}");
        serde_json::from_str(r["content"][0]["text"].as_str().unwrap()).unwrap()
    }
    fn refuse(&mut self, name: &str, args: Value) {
        let r = self.request("tools/call", json!({"name":name,"arguments":args}));
        assert_eq!(r["isError"], true, "{name}: {r}");
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        self.child.wait().unwrap();
    }
}

#[test]
fn operational_tools_report_permissions_and_refresh_only_the_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let mut s = Session::new(&root, true);
    let tools = s.request("tools/list", json!({}));
    let tools = tools["tools"].as_array().unwrap();
    for name in [
        "capabilities",
        "search_status",
        "search_reindex",
        "validate",
        "read_file",
    ] {
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("missing {name}"));
        assert_eq!(tool["inputSchema"]["additionalProperties"], false);
        s.refuse(name, json!({"repair":true}));
    }
    let caps = s.call("capabilities", json!({}));
    assert_eq!(caps["read_only"], true);
    assert_eq!(caps["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(
        caps["tools"],
        json!(tools.iter().map(|t| &t["name"]).collect::<Vec<_>>())
    );
    let original = fs::read(root.join("notes/index.toml")).unwrap();
    let status = |s: &mut Session| s.call("search_status", json!({}))["state"].clone();
    assert_eq!(status(&mut s), "indexed");
    fs::write(root.join("notes/index.md"), "unindexedword").unwrap();
    assert_eq!(status(&mut s), "stale");
    let definition = root.join("type/note.md");
    let saved = fs::read(&definition).unwrap();
    fs::remove_file(&definition).unwrap();
    let report = s.call("validate", json!({}));
    assert_eq!(report["ok"], false);
    assert!(
        report["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["path"] == "type/note.toml" && d["severity"] == "error"),
        "{report}"
    );
    fs::write(&definition, saved).unwrap();
    assert_eq!(s.call("search_reindex", json!({}))["ok"], true);
    assert_eq!(status(&mut s), "indexed");
    assert_eq!(
        s.call("search", json!({"q":"unindexedword"}))["results"][0]["id"],
        "notes"
    );
    assert_eq!(fs::read(root.join("notes/index.toml")).unwrap(), original);
    fs::write(root.join("notes/raw.txt"), "one").unwrap();
    assert_eq!(status(&mut s), "stale");
    let rules = fs::read(root.join("ontology.toml")).unwrap();
    fs::write(root.join("ontology.toml"), "[").unwrap();
    s.refuse("search_reindex", json!({}));
    assert_eq!(status(&mut s), "failed");
    fs::write(root.join("ontology.toml"), rules).unwrap();
    s.call("search_reindex", json!({}));
    assert_eq!(status(&mut s), "indexed");
}

#[test]
fn unrelated_writes_do_not_certify_an_old_index() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let mut s = Session::new(&root, false);
    let caps = s.call("capabilities", json!({}));
    assert_eq!(caps["read_only"], false);
    assert!(caps["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|t| t == "create_document"));
    let status = |s: &mut Session| s.call("search_status", json!({}));
    fs::write(root.join("notes/raw.txt"), "outside").unwrap();
    assert_eq!(status(&mut s)["state"], "stale");
    let create = |s: &mut Session, title: &str| {
        s.call(
            "create_document",
            json!({"type":"note","title":title,"body":"test"}),
        )
    };
    create(&mut s, "First");
    assert_eq!(status(&mut s)["state"], "stale");
    let rules = fs::read(root.join("ontology.toml")).unwrap();
    fs::write(root.join("ontology.toml"), "[").unwrap();
    s.refuse("search_reindex", json!({}));
    fs::write(root.join("ontology.toml"), rules).unwrap();
    create(&mut s, "Second");
    assert_eq!(status(&mut s)["state"], "failed");
    s.call("search_reindex", json!({}));
    let good = status(&mut s);
    assert_eq!(good["state"], "indexed");
    fs::remove_file(good["index_path"].as_str().unwrap()).unwrap();
    assert_eq!(status(&mut s)["state"], "missing");
    let path = Path::new(good["index_path"].as_str().unwrap());
    assert!(!path.exists());
    fs::write(path, "not a database").unwrap();
    s.refuse("search_status", json!({}));
    assert_eq!(fs::read(path).unwrap(), b"not a database");
    s.call("search_reindex", json!({}));
    assert_eq!(status(&mut s)["state"], "indexed");
}

#[test]
fn folder_files_are_bounded_and_confined_even_when_visibility_changes() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let text = format!("{}🌍\nend", "a".repeat(4095));
    fs::write(root.join("notes/plain.txt"), &text).unwrap();
    let mut s = Session::new(&root, true);
    assert_eq!(
        s.call("get_folder", json!({"id":"notes"}))["files"],
        json!(["notes/plain.txt"])
    );
    let page = s.call("read_file", json!({"path":"notes/plain.txt"}));
    assert_eq!(page["next_offset"], 4095);
    let next = s.call(
        "read_file",
        json!({"path":"notes/plain.txt","offset":page["next_offset"]}),
    );
    assert!(next["next_offset"].is_null());
    assert_eq!(
        format!(
            "{}{}",
            page["text"].as_str().unwrap(),
            next["text"].as_str().unwrap()
        ),
        text
    );
    for path in [
        "notes//plain.txt",
        "notes/./plain.txt",
        "notes/plain.txt/",
        "notes/PLAIN.txt",
    ] {
        s.refuse("read_file", json!({"path":path}));
    }
    for n in [4096, 9000] {
        s.refuse("read_file", json!({"path":"notes/plain.txt","offset":n}));
    }
    fs::write(root.join(".gitignore"), "notes/plain.txt\n").unwrap();
    fs::write(root.join(".kataanignore"), "notes/hidden.txt\n").unwrap();
    for (name, data) in [
        ("hidden.txt", vec![65]),
        (".private.txt", vec![65]),
        ("file.pdf", vec![1]),
        ("huge.txt", vec![65; 1048577]),
        ("binary.txt", vec![255]),
        ("nul.txt", vec![0]),
    ] {
        fs::write(root.join("notes").join(name), data).unwrap();
    }
    // A malformed leaf is skipped by the document loader. Its sidecar must
    // not become a standalone file as a result.
    fs::write(root.join("notes/broken.md"), "broken").unwrap();
    fs::write(root.join("notes/broken.toml"), "secret = [").unwrap();
    fs::write(tmp.path().join("outside.txt"), "secret").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(tmp.path().join("outside.txt"), root.join("notes/link.txt")).unwrap();
        symlink(tmp.path(), root.join("other")).unwrap();
        fs::hard_link(tmp.path().join("outside.txt"), root.join("notes/hard.txt")).unwrap();
    }
    s.call("search_reindex", json!({}));
    assert_eq!(
        s.call("search", json!({"q":"secret"}))["results"],
        json!([])
    );
    for path in [
        "../outside.txt",
        "notes/../../outside.txt",
        "notes/index.toml",
        "notes/broken.toml",
        "notes/INDEX.TOML",
        "notes/link.txt",
        "notes/hard.txt",
        "notes/missing.txt",
        "other/outside.txt",
        "notes/hidden.txt",
        "notes/.private.txt",
        "notes/file.pdf",
        "notes/huge.txt",
        "notes/plain.txt",
        "notes/binary.txt",
        "notes/nul.txt",
    ] {
        s.refuse("read_file", json!({"path":path}));
    }
    s.refuse("read_file", json!({"path":root.join("notes/plain.txt")}));
    assert!(!s.call("get_folder", json!({"id":"notes"}))["files"]
        .as_array()
        .unwrap()
        .iter()
        .any(|f| f == "notes/plain.txt"));
}

#[test]
fn repeated_queries_track_external_edits_and_never_fall_back_after_load_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("vault");
    kataan_core::init::init_vault(&root, "Test").unwrap();
    let mut writer = Session::new(&root, false);
    let mut reader = Session::new(&root, true);
    let query = json!({"ids":["notes/test"],"include":"markdown"});
    let fetch = |s: &mut Session| s.call("documents", query.clone())["documents"].clone();
    assert_eq!(fetch(&mut reader), json!([]));
    writer.call(
        "create_document",
        json!({"type":"note","title":"Test","body":"old","aliases":["Before"]}),
    );
    assert_eq!(fetch(&mut reader)[0]["markdown"], "old");
    fs::write(root.join("notes/test.md"), "new").unwrap();
    assert_eq!(fetch(&mut reader)[0]["markdown"], "new");
    let path = root.join("notes/test.toml");
    let modified = path.metadata().unwrap().modified().unwrap();
    let original = fs::read_to_string(&path).unwrap();
    fs::write(&path, original.replace("Before", "Edited")).unwrap();
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(modified)
        .unwrap();
    assert_eq!(fetch(&mut reader)[0]["title"], "Edited");
    let rules = root.join("ontology.toml");
    let saved = fs::read(&rules).unwrap();
    fs::write(&rules, "[").unwrap();
    reader.refuse("documents", query.clone());
    fs::write(&rules, saved).unwrap();
    let ty = root.join("type/note.toml");
    let definition = fs::read(&ty).unwrap();
    fs::write(&ty, "[").unwrap();
    reader.refuse("documents", query.clone());
    fs::write(&ty, definition).unwrap();
    assert_eq!(fetch(&mut reader)[0]["title"], "Edited");
    fs::remove_file(&path).unwrap();
    assert_eq!(fetch(&mut reader), json!([]));
    fs::write(&path, original).unwrap();
    assert_eq!(fetch(&mut reader)[0]["title"], "Before");
    writer.call(
        "update_document",
        json!({"id":"notes/test","aliases":["Writer"]}),
    );
    assert_eq!(fetch(&mut reader)[0]["title"], "Writer");
    assert_eq!(fetch(&mut writer), fetch(&mut reader));
}
