//! A request can select only a visible standalone file, never an arbitrary path.
use super::{parse_args, to_json, LoadedVault};
use anyhow::{ensure, Result};
use kataan_search::{read_standalone_text, standalone_files};
use serde_json::{json, Value};
use std::path::Path;

#[derive(serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct ReadFile {
    path: String,
    /// UTF-8 byte position.
    #[serde(default)]
    offset: usize,
}

pub(super) fn listing(loaded: &LoadedVault, folder: &str) -> Result<Vec<String>> {
    Ok(standalone_files(loaded)?
        .into_iter()
        .filter(|p| p.parent() == Some(Path::new(folder)))
        .map(|p| p.to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"))
        .collect())
}

pub(super) fn read(root: &Path, args: &Value) -> Result<String> {
    let request: ReadFile = parse_args("read_file", args)?;
    let loaded = LoadedVault::load(root)?;
    let contents = read_standalone_text(&loaded, &request.path)?;
    let offset = request.offset;
    ensure!(
        contents.is_char_boundary(offset),
        "offset must be a UTF-8 byte boundary in the file"
    );
    let end = contents.floor_char_boundary(offset + 4096);
    let next = (end < contents.len()).then_some(end);
    to_json(
        &json!({"path":request.path,"offset":offset,"text":&contents[offset..end],"next_offset":next,"total_bytes":contents.len()}),
    )
}
