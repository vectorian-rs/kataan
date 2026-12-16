use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use crate::{
    checksum,
    constants::VAULT_CONFIG_FILE,
    document::DocumentMetadata,
    graph::VaultGraph,
    id::CanonicalId,
    index::{FolderIndex, VaultConfig},
    ontology::Ontology,
    types::TypeRegistry,
    walk::{walk_type_folder, VaultEntry},
    Error, Result,
};

#[derive(Debug, Clone)]
pub struct Vault {
    pub root: PathBuf,
    pub index: VaultConfig,
}

#[derive(Debug, Clone)]
pub struct DocumentRecord {
    pub id: CanonicalId,
    pub metadata: DocumentMetadata,
    pub markdown_path: PathBuf,
    pub toml_path: PathBuf,
    pub ancestors: Vec<String>,
    pub facets: Vec<String>,
    pub is_folder_index: bool,
    pub markdown_checksum: Option<String>,
    pub toml_checksum: String,
}

impl DocumentRecord {
    /// A summary must not read Markdown. A folder index has its folder's ID.
    pub fn title(&self) -> String {
        crate::document::display_name(&self.metadata)
            .unwrap_or_else(|| crate::title::title_from_id(self.id.as_str()))
    }

    /// Bind the bytes actually returned to the sidecar we parsed. The loaded
    /// index can predate an external edit, so never use its cached body hash
    /// for the on-demand read.
    pub fn revision_for(&self, markdown: &str) -> String {
        self.revision(&checksum::blake3_bytes(markdown.as_bytes()))
    }

    pub(crate) fn revision(&self, markdown_checksum: &str) -> String {
        checksum::blake3_bytes(format!("{}:{markdown_checksum}", self.toml_checksum).as_bytes())
    }
}

pub type LoadedDocument = DocumentRecord;

#[derive(Debug, Clone)]
pub struct DocumentContent {
    pub revision: String,
    pub id: CanonicalId,
    pub metadata: DocumentMetadata,
    pub markdown: String,
    pub ancestors: Vec<String>,
    pub facets: Vec<String>,
    pub is_folder_index: bool,
}

#[derive(Debug, Clone)]
pub struct LoadedVault {
    pub root: PathBuf,
    pub index: VaultConfig,
    pub type_registry: TypeRegistry,
    pub ontology: Ontology,
    pub documents: BTreeMap<CanonicalId, DocumentRecord>,
    pub graph: VaultGraph,
}

/// A document located in the vault: its canonical id, where it sits, and
/// whether it is a folder's own index rather than a leaf.
///
/// The shape every surface returns for a resolution. `folder` and `type_folder`
/// are derived from the id, and `is_folder_index` is the one part that needs
/// the loaded vault — which is why this is built here and not from an id alone.
#[derive(
    Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, schemars::JsonSchema,
)]
pub struct ResolvedDocument {
    pub id: String,
    /// The folder containing the document, or the empty string at the root.
    pub folder: String,
    /// The document's top-level folder, which is its type folder.
    pub type_folder: String,
    /// Whether this id names a folder's `index` pair rather than a leaf
    /// document. A caller routing to it needs to know: a folder index is
    /// reached as the folder, not as a document inside it.
    pub is_folder_index: bool,
}

impl LoadedVault {
    pub fn load(root: impl AsRef<Path>) -> Result<Self> {
        let vault = Vault::open(root)?;
        vault.load()
    }

    pub fn get_document(&self, id: &CanonicalId) -> Option<&DocumentRecord> {
        self.documents.get(id)
    }

    pub fn read_markdown(&self, id: &CanonicalId) -> Result<String> {
        let record = self
            .documents
            .get(id)
            .ok_or_else(|| Error::InvalidVaultStructure(format!("unknown document `{id}`")))?;
        std::fs::read_to_string(&record.markdown_path).map_err(|source| Error::Io {
            path: record.markdown_path.clone(),
            source,
        })
    }

    /// Resolve a filesystem path to the canonical id of the document it belongs
    /// to, for consumers that reference vault files by path rather than by id.
    ///
    /// Accepts either side of a document pair (`notes/x.md`, `notes/x.toml`), a
    /// folder's `index` pair (which resolves to the folder id), and the
    /// extensionless form (`notes/x`). The path may be vault-relative or
    /// absolute inside the vault root.
    ///
    /// Returns `None` unless the result is a document already loaded in this
    /// vault, so a path outside the root, or one naming a deleted or ignored
    /// file, cannot resolve. Traversal is rejected before the lookup:
    /// [`CanonicalId::parse`] refuses any segment containing `.`.
    /// A resolved document: its id plus enough context to fetch or route to it
    /// without a second lookup.
    ///
    /// Lives here rather than in a surface so HTTP and MCP cannot answer the
    /// same question differently. They used to: the same `resolve_path` gave a
    /// browser four fields and an agent two, because each surface built its own
    /// projection and only one of them was ever extended.
    pub fn resolved(&self, id: &CanonicalId) -> ResolvedDocument {
        ResolvedDocument {
            id: id.as_str().to_owned(),
            folder: id.containing_folder().to_owned(),
            type_folder: id.top_level_folder().to_owned(),
            is_folder_index: self
                .documents
                .get(id)
                .is_some_and(|record| record.is_folder_index),
        }
    }

    pub fn resolve_path(&self, path: impl AsRef<Path>) -> Option<&CanonicalId> {
        let path = path.as_ref();
        let relative = if path.is_absolute() {
            strip_vault_root(&self.root, path)?
        } else {
            path
        };

        // `./a/b` and `a/b` name the same document.
        let cleaned: PathBuf = relative
            .components()
            .filter(|component| !matches!(component, std::path::Component::CurDir))
            .collect();
        if cleaned.as_os_str().is_empty() {
            return None;
        }

        // Documents are addressed by either file of the pair; ids themselves
        // carry no extension, so fall back to parsing the path as an id.
        let id = CanonicalId::from_document_path(&cleaned)
            .or_else(|_| CanonicalId::parse(cleaned.to_string_lossy()))
            .ok()?;
        self.documents.get_key_value(&id).map(|(id, _)| id)
    }
}

/// Make an absolute path vault-relative, tolerating a root that is stored
/// uncanonicalized while the caller passes a resolved path (or vice versa).
fn strip_vault_root<'a>(root: &Path, path: &'a Path) -> Option<&'a Path> {
    if let Ok(relative) = path.strip_prefix(root) {
        return Some(relative);
    }
    path.strip_prefix(root.canonicalize().ok()?).ok()
}

impl Vault {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let index_path = root.join(VAULT_CONFIG_FILE);
        let index_text = std::fs::read_to_string(&index_path).map_err(|source| Error::Io {
            path: index_path.clone(),
            source,
        })?;
        let index: crate::index::VaultConfig =
            toml::from_str(&index_text).map_err(|source| Error::TomlParse {
                path: index_path.clone(),
                source,
            })?;
        // Before anything else reads the vault. Every entry point opens through
        // here, so one check covers the CLI, the server and the MCP.
        if !index.schema_is_supported_by(crate::constants::SCHEMA_VERSION) {
            return Err(Error::UnsupportedSchemaVersion {
                path: index_path,
                found: index.schema_version.clone(),
                supported: crate::constants::SCHEMA_VERSION.to_owned(),
            });
        }
        Ok(Self { root, index })
    }

    pub fn load_folder_index(&self, folder: &str) -> Result<FolderIndex> {
        let path = self.root.join(folder).join("index.toml");
        let text = std::fs::read_to_string(&path).map_err(|source| Error::Io {
            path: path.clone(),
            source,
        })?;
        toml::from_str(&text).map_err(|source| Error::TomlParse { path, source })
    }

    pub fn load_documents(&self) -> Result<Vec<DocumentRecord>> {
        let ignore = crate::scan::ScanIgnore::load(&self.root, &self.index.scan)?;
        self.load_documents_with_ignore(&ignore)
    }

    /// Like [`load_documents`](Self::load_documents) but reuses an already-built
    /// ignore matcher, so callers that have loaded one (e.g. validation) don't
    /// re-read `.kataanignore` and recompile the globs a second time.
    pub(crate) fn load_documents_with_ignore(
        &self,
        ignore: &crate::scan::ScanIgnore,
    ) -> Result<Vec<DocumentRecord>> {
        let mut entries = Vec::new();
        for folder in self.index.type_folders.values() {
            // Untrusted: a cloned vault could point a type folder outside its
            // own tree. `validate` reports this; loading simply skips it.
            if !crate::index::is_safe_type_folder(folder) {
                continue;
            }
            let folder_path = self.root.join(folder);
            if crate::walk::is_regular_dir(&folder_path) {
                match walk_type_folder(&self.root, folder, ignore) {
                    Ok(batch) => entries.extend(batch),
                    Err(error) => {
                        // As in the serial walk, errors in earlier folders win.
                        self.read_entries(&entries)?;
                        return Err(error);
                    }
                }
            }
        }
        let mut documents = self.read_entries(&entries)?;
        documents.sort_by(|left, right| left.id.cmp(&right.id));
        Ok(documents)
    }

    pub fn load(&self) -> Result<LoadedVault> {
        let type_registry = TypeRegistry::load(self)?;
        let ontology = Ontology::load(&self.root)?;
        let documents = self
            .load_documents()?
            .into_iter()
            .map(|document| (document.id.clone(), document))
            .collect::<BTreeMap<_, _>>();
        let graph = VaultGraph::build_with_ontology(documents.values().cloned(), Some(&ontology))?;

        Ok(LoadedVault {
            root: self.root.clone(),
            index: self.index.clone(),
            type_registry,
            ontology,
            documents,
            graph,
        })
    }

    pub fn load_graph(&self) -> Result<VaultGraph> {
        let ontology = Ontology::load(&self.root).ok();
        VaultGraph::build_with_ontology(self.load_documents()?, ontology.as_ref())
    }

    pub fn load_document(&self, id: &CanonicalId) -> Result<DocumentContent> {
        let record = self.load_document_record(id)?;
        let markdown =
            std::fs::read_to_string(&record.markdown_path).map_err(|source| Error::Io {
                path: record.markdown_path.clone(),
                source,
            })?;

        Ok(DocumentContent {
            revision: record.revision_for(&markdown),
            id: record.id,
            metadata: record.metadata,
            markdown,
            ancestors: record.ancestors,
            facets: record.facets,
            is_folder_index: record.is_folder_index,
        })
    }

    pub fn load_document_record(&self, id: &CanonicalId) -> Result<DocumentRecord> {
        let folder_index_toml = self.root.join(id.folder_index_toml_path());
        if crate::walk::is_regular_file(&folder_index_toml) {
            let entry = VaultEntry::FolderIndex {
                id: id.clone(),
                markdown_path: self.root.join(id.folder_index_markdown_path()),
                toml_path: folder_index_toml,
            };
            return self.load_entry(&entry);
        }

        let toml_path = self.root.join(id.toml_path());
        // Absent is "no such document", not "the filesystem failed". Every
        // mutation loads its target through here, and reporting a missing one
        // as an I/O error made `PATCH` on an unknown id a 500 while `GET` on
        // the same id was a 404.
        if !crate::walk::is_regular_file(&toml_path) {
            return Err(Error::NotFound(id.as_str().to_owned()));
        }
        let (metadata, _) = read_metadata(&toml_path)?;
        // `markdown` is attacker-controllable TOML; it must be a plain filename
        // inside the document's own folder, never a path that escapes the vault
        // (e.g. "../../etc/passwd" or "/etc/passwd").
        if !is_plain_filename(&metadata.markdown) {
            return Err(Error::InvalidVaultStructure(format!(
                "document `{id}` has an unsafe markdown path `{}`",
                metadata.markdown
            )));
        }
        let markdown_path = self.root.join(id.folder()).join(&metadata.markdown);
        let entry = VaultEntry::Document {
            id: id.clone(),
            markdown_path,
            toml_path,
        };
        self.load_entry(&entry)
    }

    // Reading and parsing independent sidecars dominates large vault loads. Keep
    // small loads serial, bound fan-out, and consume results in discovery order
    // (including which malformed entry reports an error first). Never retain a
    // snapshot across calls: changes to files, rules and permissions apply now.
    fn read_entries(&self, entries: &[VaultEntry]) -> Result<Vec<DocumentRecord>> {
        let read = |batch: &[VaultEntry]| {
            let mut documents = Vec::with_capacity(batch.len());
            for entry in batch {
                match self.load_entry(entry) {
                    Ok(document) => documents.push(document),
                    Err(Error::TomlParse { .. }) if !entry.is_folder_index() => continue,
                    Err(error) => return Err(error),
                }
            }
            Ok(documents)
        };
        let workers = (entries.len() / 96).min(6);
        if workers < 2 {
            return read(entries);
        }
        let workers = workers.min(std::thread::available_parallelism().map_or(1, usize::from));
        std::thread::scope(|scope| {
            let mut chunks = entries.chunks(entries.len().div_ceil(workers));
            let first = chunks.next().unwrap();
            let handles = chunks
                .map(|batch| {
                    // If the process cannot start another worker, read that
                    // batch on the caller instead of failing a valid query.
                    let handle =
                        std::thread::Builder::new().spawn_scoped(scope, move || read(batch));
                    (batch, handle)
                })
                .collect::<Vec<_>>();
            let mut documents = read(first)?;
            for (batch, handle) in handles {
                documents.extend(match handle {
                    Ok(worker) => worker.join().unwrap()?,
                    Err(_) => read(batch)?,
                });
            }
            Ok(documents)
        })
    }

    fn load_entry(&self, entry: &VaultEntry) -> Result<DocumentRecord> {
        let (metadata, toml_checksum) = read_metadata(entry.toml_path())?;
        let id = entry.id().clone();
        let ancestors = id
            .ancestors()
            .into_iter()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        let facets = facets_for(&metadata, &ancestors);
        let markdown_checksum = if crate::walk::is_regular_file(entry.markdown_path()) {
            Some(checksum::blake3_file(entry.markdown_path())?)
        } else {
            None
        };

        Ok(DocumentRecord {
            id,
            metadata,
            markdown_path: entry.markdown_path().to_path_buf(),
            toml_path: entry.toml_path().to_path_buf(),
            ancestors,
            facets,
            is_folder_index: entry.is_folder_index(),
            markdown_checksum,
            toml_checksum,
        })
    }
}

fn read_metadata(path: &Path) -> Result<(DocumentMetadata, String)> {
    let toml_text = std::fs::read_to_string(path).map_err(|source| Error::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let metadata = toml::from_str(&toml_text).map_err(|source| Error::TomlParse {
        path: path.to_path_buf(),
        source,
    })?;
    Ok((metadata, checksum::blake3_bytes(toml_text.as_bytes())))
}

/// True if `name` is a single plain filename component — no separators, no
/// `.`/`..`, not absolute — so joining it to a folder cannot escape that folder.
fn is_plain_filename(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

fn facets_for(metadata: &DocumentMetadata, ancestors: &[String]) -> Vec<String> {
    let mut facets = ancestors.to_vec();
    for label in &metadata.labels {
        if !facets.contains(label) {
            facets.push(label.clone());
        }
    }
    facets
}

mod folder;
pub use folder::{Folder, FolderChild};

#[cfg(test)]
mod tests;
