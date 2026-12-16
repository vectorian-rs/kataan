//! One definition of a browsable folder for HTTP and MCP.
use super::{DocumentRecord, LoadedVault};
use crate::{
    id::CanonicalId,
    ignore::VaultIgnore,
    walk::{is_regular_dir, is_regular_file},
    Error, Result,
};

pub enum Folder<'a> {
    Indexed(&'a DocumentRecord),
    /// A declared root without an index (e.g. code/), or a directory below it.
    FileBacked(Vec<FolderChild>),
}

pub struct FolderChild {
    pub id: String,
    pub name: String,
    pub has_index: bool,
}

impl LoadedVault {
    pub fn folder(&self, id: &CanonicalId, ignore: &VaultIgnore) -> Result<Folder<'_>> {
        if let Some(record) = self.documents.get(id) {
            return if record.is_folder_index {
                Ok(Folder::Indexed(record))
            } else {
                Err(Error::InvalidRequest(format!(
                    "document `{id}` is not a folder"
                )))
            };
        }
        let missing = || Error::NotFound(format!("folder `{id}` does not exist"));
        let top = id.top_level_folder();
        if self.index.type_for_folder(top).is_none()
            || self
                .documents
                .contains_key(&CanonicalId::parse(top).map_err(|_| missing())?)
        {
            return Err(missing());
        }
        // Reject symlinks at every level, not just at the leaf.
        let mut path = self.root.clone();
        for part in id.as_str().split('/') {
            path.push(part);
            if !is_regular_dir(&path) || ignore.should_ignore_path(&path) {
                return Err(missing());
            }
        }
        let io = |source| Error::Io {
            path: path.clone(),
            source,
        };
        let mut folders = Vec::new();
        for entry in std::fs::read_dir(&path).map_err(io)? {
            let entry = entry.map_err(io)?;
            let dir = entry.path();
            if !is_regular_dir(&dir) || ignore.should_ignore_path(&dir) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            folders.push(FolderChild {
                id: format!("{id}/{name}"),
                name,
                has_index: is_regular_file(&dir.join("index.md"))
                    && is_regular_file(&dir.join("index.toml")),
            });
        }
        folders.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(Folder::FileBacked(folders))
    }
}
