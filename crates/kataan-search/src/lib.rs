use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use kataan_core::vault::{DocumentRecord, LoadedVault};
use rusqlite::{params, Connection};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct SearchQuery {
    /// Keyword text. Omit for a filtered listing.
    pub q: Option<String>,
    /// document, folder or file. Folder indexes can represent entities. Files have paths, not ids.
    pub kind: Option<String>,
    /// Document type; exact by default.
    #[serde(rename = "type")]
    pub type_filter: Option<String>,
    /// With type: true also matches descendants.
    #[serde(default, deserialize_with = "kataan_core::wire::present_or_absent")]
    #[schemars(with = "bool")]
    pub include_subtypes: Option<bool>,
    /// Restrict to a status.
    pub status: Option<String>,
    /// Restrict to a facet.
    pub facet: Option<String>,
    /// Literal document id or file path, including descendants.
    pub path_prefix: Option<String>,
    /// Page size, default 20, capped at 100. When included, aggregate facets count all matches.
    #[serde(default, deserialize_with = "kataan_core::wire::positive_limit")]
    #[schemars(range(min = 1, max = 100))]
    pub limit: Option<usize>,
    /// Number of matches to skip.
    pub offset: Option<usize>,
    /// Set false to include aggregate facet counts. Hits always keep their facets.
    #[serde(default, deserialize_with = "kataan_core::wire::present_or_absent")]
    #[schemars(with = "bool", default = "mcp_compact_default")]
    pub compact: Option<bool>,
}

// The generated input schema is advertised by MCP. HTTP defaults to full pages.
pub fn mcp_compact_default() -> bool {
    true
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum SearchView {
    Full(SearchResponse),
    Compact(SearchPage),
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResponse {
    pub query: String,
    pub mode: SearchMode,
    pub results: Vec<SearchResult>,
    pub facets: Vec<SearchFacetCount>,
}

/// A lookup page without aggregate counts. Per-hit facets are still present.
#[derive(Debug, Serialize, JsonSchema)]
pub struct SearchPage {
    pub query: String,
    pub mode: SearchMode,
    pub results: Vec<SearchResult>,
}

/// How the results were found.
///
/// One variant today. It is an enum rather than a `&str` because the field is
/// published, and the point at which a second mode arrives is the point at
/// which every reader needs to know there are two.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum SearchMode {
    Keyword,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchResult {
    pub kind: Kind,
    pub id: Option<String>,
    pub path: String,
    pub title: Option<String>,
    pub r#type: Option<String>,
    pub status: Option<String>,
    pub extension: Option<String>,
    pub facets: Vec<String>,
    pub snippet: Option<String>,
    pub score: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq)]
pub struct SearchFacetCount {
    pub facet: String,
    pub count: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct SearchStatus {
    pub index_path: String,
    pub exists: bool,
    pub item_count: usize,
    pub document_count: usize,
    pub folder_count: usize,
    pub file_count: usize,
    pub last_indexed_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ReindexResponse {
    pub ok: bool,
    pub index_path: String,
    pub item_count: usize,
    pub document_count: usize,
    pub folder_count: usize,
    pub file_count: usize,
    pub indexed_at: String,
}

#[derive(Debug, Clone)]
pub struct SearchIndex {
    path: PathBuf,
}

impl SearchIndex {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create search index directory `{}`",
                    parent.display()
                )
            })?;
        }
        let connection = match Self::open_configured(&path) {
            Ok(connection) => connection,
            // The index is derived from the vault and lives at an opaque
            // cache path a user cannot reasonably find, so a corrupt file
            // would otherwise be a permanent, unfixable failure. Nothing is
            // lost by recreating it.
            Err(_) => {
                std::fs::remove_file(&path).ok();
                Self::open_configured(&path)
                    .with_context(|| format!("failed to open search index `{}`", path.display()))?
            }
        };
        prepare_cache(&connection)?;
        Ok(Self { path })
    }

    /// Open and configure a connection, surfacing a corrupt file as an error.
    fn open_configured(path: &Path) -> Result<Connection> {
        let connection = Connection::open(path)?;
        configure_connection(&connection)?;
        Ok(connection)
    }

    pub fn open_default(vault_root: impl AsRef<Path>) -> Result<Self> {
        Self::open(default_index_path(vault_root.as_ref()))
    }

    /// Resolve the default index path without touching disk, so callers can
    /// cache a handle at startup and let the SQLite file be created lazily on
    /// first use (via [`connect`](Self::connect)). Unlike [`open_default`], this
    /// neither creates the directory nor the database, so it never fails and
    /// leaves the "index exists" status accurate until the index is first used.
    pub fn at_default_path(vault_root: impl AsRef<Path>) -> Self {
        Self {
            path: default_index_path(vault_root.as_ref()),
        }
    }

    pub fn status_for_vault(vault_root: impl AsRef<Path>) -> Result<SearchStatus> {
        Self::status_at_path(default_index_path(vault_root.as_ref()))
    }

    pub fn status_at_path(path: impl AsRef<Path>) -> Result<SearchStatus> {
        let path = path.as_ref().to_path_buf();
        if !path.exists() {
            return Ok(SearchStatus {
                index_path: path.display().to_string(),
                exists: false,
                item_count: 0,
                document_count: 0,
                folder_count: 0,
                file_count: 0,
                last_indexed_at: None,
            });
        }

        let index = Self::open(&path)?;
        index.status()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn reindex_loaded(&self, loaded: &LoadedVault) -> Result<ReindexResponse> {
        // Opening/configuring the database is operational, not evidence that
        // its derived schema needs replacing. Only preparation may recover.
        let mut connection = self.open_database()?;
        prepare_reindex(&mut connection)?;
        let indexed_at = kataan_core::time::unix_timestamp_string();
        let transaction = connection.transaction()?;

        // Drop and recreate rather than DELETE, so an index built on an older
        // schema is rebuilt with the current columns instead of failing inserts.
        reset_schema(&transaction)?;

        let mut item_count = 0usize;
        let mut document_count = 0usize;
        let mut folder_count = 0usize;
        let mut file_count = 0usize;

        for record in loaded.documents.values() {
            let markdown = loaded
                .read_markdown(&record.id)
                .with_context(|| format!("failed to read markdown for `{}`", record.id))?;
            let item = SearchItem::from_document_record(loaded, record, &markdown)?;

            insert_item(&transaction, &item)?;
            item_count += 1;
            match item.kind {
                Kind::Folder => folder_count += 1,
                Kind::Document => document_count += 1,
                Kind::File => file_count += 1,
            }
        }

        for item in file_items(loaded)? {
            insert_item(&transaction, &item)?;
            item_count += 1;
            file_count += 1;
        }

        transaction.execute(
            "INSERT OR REPLACE INTO search_metadata(key, value) VALUES (?1, ?2)",
            params!["last_indexed_at", indexed_at],
        )?;
        set_artifact_policy(&transaction)?;
        transaction.commit()?;

        Ok(ReindexResponse {
            ok: true,
            index_path: self.path.display().to_string(),
            item_count,
            document_count,
            folder_count,
            file_count,
            indexed_at,
        })
    }

    /// Bring one document's entry up to date without rebuilding the index.
    ///
    /// A write changes one document, and `reindex_loaded` responded by dropping
    /// all four tables and re-reading every markdown body in the vault — 766
    /// file reads and 766 inserts to record one change. Every mutation on every
    /// surface ends in a refresh, so that was the largest remaining cost of a
    /// write.
    ///
    /// Everything is keyed by `item_key`, so the scoped delete is exact. An id
    /// no longer present in the vault is simply removed.
    ///
    /// Returns `false` when the index could not be updated in place — it does
    /// not exist yet, or predates the current schema, in which case the columns
    /// this inserts into may be absent. The caller falls back to a full
    /// reindex, which is what `reindex_loaded`'s drop-and-recreate is for.
    /// Refresh a written document *and* the folder indexes above it.
    ///
    /// A write does not only change the document named. Creating
    /// `notes/fresh-folder/deep` makes `notes/fresh-folder` exist for the first
    /// time — the rebuild generates its index pair — and every ancestor's
    /// folder checksum changes. Refreshing only the requested id left the new
    /// folder reachable by id and by folder listing, but absent from search
    /// until something triggered a full reindex.
    ///
    /// Both write surfaces call this rather than `refresh_document`, so neither
    /// can be the one that forgets.
    pub fn refresh_document_tree(
        &self,
        loaded: &LoadedVault,
        id: &kataan_core::id::CanonicalId,
    ) -> Result<bool> {
        if !self.refresh_document(loaded, id)? {
            return Ok(false);
        }
        for ancestor in ancestor_ids(id) {
            if !self.refresh_document(loaded, &ancestor)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub fn refresh_document(
        &self,
        loaded: &LoadedVault,
        id: &kataan_core::id::CanonicalId,
    ) -> Result<bool> {
        let mut connection = self.open_connection()?;
        let transaction = connection.transaction()?;

        // "Has this index ever been built?", not "does the file exist". Opening
        // a connection *creates* the file and its empty schema — `search()`
        // does it on the first query — so `exists()` was true long before there
        // was anything in it. A write would then amend an empty index and
        // report success, leaving the vault with exactly one searchable
        // document and nothing to ever trigger a rebuild.
        if read_last_indexed_at(&transaction)?.is_none() {
            return Ok(false);
        }

        // Both spellings, always. A document that changed folder status is
        // indexed under the *other* one, and the key derived from the current
        // record can never be that one — so a conditional second delete could
        // not do this job.
        for kind in [Kind::Document, Kind::Folder] {
            delete_item(&transaction, &kind.item_key(id.as_str()))?;
        }

        let Some(record) = loaded.documents.get(id) else {
            // Gone from the vault: the deletes above are the whole update.
            transaction.commit()?;
            return Ok(true);
        };

        let markdown = loaded
            .read_markdown(id)
            .with_context(|| format!("failed to read markdown for `{id}`"))?;
        let item = SearchItem::from_document_record(loaded, record, &markdown)?;

        if let Err(error) = insert_item(&transaction, &item) {
            // Most likely an index built on an older schema, whose columns this
            // insert does not match — the caller falls back to a full rebuild.
            // The transaction rolls back on drop, so nothing is half-written.
            tracing::debug!(error = %error, "incremental search update failed; rebuilding");
            return Ok(false);
        }

        // Kept truthful: every write now takes this path, so leaving the marker
        // to `reindex_loaded` alone would make a current index report an
        // ever-staler timestamp — and it is the marker the check above reads.
        set_last_indexed_at(&transaction, &kataan_core::time::unix_timestamp_string())?;
        transaction.commit()?;
        Ok(true)
    }

    pub fn search_view(
        &self,
        query: &SearchQuery,
        default_compact: bool,
        registry: Option<&kataan_core::types::TypeRegistry>,
    ) -> Result<SearchView> {
        if query.compact.unwrap_or(default_compact) {
            self.search_inner(query, false, registry)
                .map(|(page, _)| SearchView::Compact(page))
        } else {
            self.search_with_types(query, registry)
                .map(SearchView::Full)
        }
    }

    pub fn search(&self, query: &SearchQuery) -> Result<SearchResponse> {
        self.search_with_types(query, None)
    }

    pub fn search_with_types(
        &self,
        query: &SearchQuery,
        registry: Option<&kataan_core::types::TypeRegistry>,
    ) -> Result<SearchResponse> {
        let (page, facets) = self.search_inner(query, true, registry)?;
        Ok(SearchResponse {
            query: page.query,
            mode: page.mode,
            results: page.results,
            facets,
        })
    }

    pub fn search_compact(&self, query: &SearchQuery) -> Result<SearchPage> {
        self.search_inner(query, false, None).map(|(page, _)| page)
    }

    fn search_inner(
        &self,
        query: &SearchQuery,
        count_facets: bool,
        registry: Option<&kataan_core::types::TypeRegistry>,
    ) -> Result<(SearchPage, Vec<SearchFacetCount>)> {
        let connection = self.connect()?;
        let raw_query = query.q.as_deref().unwrap_or_default().trim().to_owned();
        let fts_query = fts_query_for(&raw_query);
        let limit = query.limit.unwrap_or(20).clamp(1, 100);
        // Bound it: `offset as i64` above i64::MAX goes negative, and SQLite
        // reads a negative OFFSET as 0 — so a client with an arithmetic bug
        // silently re-reads the first page forever.
        let offset = query.offset.unwrap_or(0).min(i64::MAX as usize);
        let filters = SearchFilters::from_query(query, registry)?;

        let rows = match (&fts_query, raw_query.is_empty()) {
            (Some(fts_query), _) => search_fts(&connection, fts_query, &filters, limit, offset)?,
            // No query text at all: this is a filtered listing.
            (None, true) => search_filtered(&connection, &filters, limit, offset)?,
            // Query text was given but nothing searchable survived tokenising
            // (`C++`, `&&`, an emoji). Falling through to the listing path
            // would present the whole vault as keyword matches.
            (None, false) => Vec::new(),
        };

        let mut results = Vec::with_capacity(rows.len());
        for row in rows {
            let facets = facets_for_item(&connection, &row.item_key)?;
            results.push(row.into_result(facets)?);
        }

        // Counted over the whole filtered match set, not the page just
        // returned. Counting the page made every number a function of `limit`
        // and hid any facet with no hit on the current page — so the one thing
        // facets are for, seeing what is available to narrow by, did not work.
        let facets = if count_facets {
            match (&fts_query, raw_query.is_empty()) {
                (Some(fts_query), _) => facet_counts_fts(&connection, fts_query, &filters)?,
                (None, true) => facet_counts_filtered(&connection, &filters)?,
                (None, false) => Vec::new(),
            }
        } else {
            Vec::new()
        };
        Ok((
            SearchPage {
                query: raw_query,
                mode: SearchMode::Keyword,
                results,
            },
            facets,
        ))
    }

    pub fn status(&self) -> Result<SearchStatus> {
        let connection = self.connect()?;
        let counts = count_by_kind(&connection)?;
        let count_of = |kind: &str| counts.get(kind).copied().unwrap_or(0);

        Ok(SearchStatus {
            index_path: self.path.display().to_string(),
            exists: true,
            item_count: counts.values().sum(),
            document_count: count_of(Kind::Document.as_str()),
            folder_count: count_of(Kind::Folder.as_str()),
            file_count: count_of(Kind::File.as_str()),
            last_indexed_at: metadata_value(&connection, "last_indexed_at")?,
        })
    }

    /// Normal reads/writes fail closed if schema or policy preparation fails.
    fn open_connection(&self) -> Result<Connection> {
        let connection = self.open_database()?;
        prepare_cache(&connection)?;
        Ok(connection)
    }

    /// No schema assumptions: explicit full rebuild can discard broken tables.
    fn open_database(&self) -> Result<Connection> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent).with_context(|| {
                format!(
                    "failed to create search index directory `{}`",
                    parent.display()
                )
            })?;
        }
        let connection = Connection::open(&self.path)
            .with_context(|| format!("failed to open search index `{}`", self.path.display()))?;
        configure_connection(&connection)?;
        Ok(connection)
    }

    fn connect(&self) -> Result<Connection> {
        self.open_connection()
    }
}

mod cache_location;
pub use cache_location::check_read_only_cache;
mod files;
mod sql;

use sql::*;

/// What an index item represents.
///
/// Public and typed, because it is published: it is `SearchResult::kind` on the
/// wire, a filter value in `SearchQuery`, and a rendered badge in the web UI.
/// It was a bare `String` on the response until the web client had to be
/// hand-edited to learn about `File` — the client's list of kinds could be
/// stricter than the server's type without anything noticing (#45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Folder,
    Document,
    /// A file in the vault that is not part of a document pair.
    ///
    /// A file has no canonical id — it is addressed by its path, which is why
    /// `SearchResult::id` is optional and `path` is not. The index schema was
    /// built this way from the start, `extension` included; nothing ever
    /// produced one.
    File,
}

impl Kind {
    /// The index's primary key for `id`. Spelled in one place: a delete built
    /// with a drifted separator matches nothing, and the stale row survives
    /// while the index reports success.
    fn item_key(self, id: &str) -> String {
        format!("{}:{id}", self.as_str())
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Folder => "folder",
            Kind::Document => "document",
            Kind::File => "file",
        }
    }

    /// Read a kind back from the index.
    ///
    /// The index is a cache this crate writes itself, so an unrecognised value
    /// means a row from an older schema or a corrupted database. Returning
    /// `None` lets the caller say which, rather than guessing a kind and
    /// returning a result that renders as something it is not.
    fn from_str(raw: &str) -> Option<Self> {
        match raw {
            "folder" => Some(Kind::Folder),
            "document" => Some(Kind::Document),
            "file" => Some(Kind::File),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
struct SearchItem {
    item_key: String,
    kind: Kind,
    id: Option<String>,
    path: String,
    title: Option<String>,
    type_name: Option<String>,
    status: Option<String>,
    extension: Option<String>,
    aliases: String,
    facets: Vec<String>,
    metadata: String,
    body: String,
}

impl SearchItem {
    /// An index entry for a plain file.
    ///
    /// No id, because a file has none: it is addressed by its path. The title
    /// is the filename, which is what a person searching for `responsibility
    /// split.pdf` actually types.
    fn from_file(relative: &std::path::Path, body: String) -> Self {
        let path = relative.to_string_lossy().replace('\\', "/");
        let title = relative
            .file_name()
            .map(|name| name.to_string_lossy().to_string());
        let extension = relative
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_owned);
        Self {
            item_key: Kind::File.item_key(&path),
            kind: Kind::File,
            id: None,
            path,
            title,
            type_name: None,
            status: None,
            extension,
            aliases: String::new(),
            facets: Vec::new(),
            metadata: String::new(),
            body,
        }
    }

    fn from_document_record(
        loaded: &LoadedVault,
        record: &DocumentRecord,
        markdown: &str,
    ) -> Result<Self> {
        let kind = if record.is_folder_index {
            Kind::Folder
        } else {
            Kind::Document
        };
        let id = record.id.as_str().to_owned();
        let path = kataan_core::walk::relative_slug(&loaded.root, &record.markdown_path);
        let title = Some(first_markdown_heading(markdown).unwrap_or_else(|| record.title()));
        let extension = record
            .markdown_path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_owned);
        let aliases = record.metadata.aliases.join(" ");
        let metadata = metadata_text(record);

        Ok(Self {
            item_key: kind.item_key(&id),
            kind,
            id: Some(id),
            path,
            title,
            type_name: Some(record.metadata.r#type.clone()),
            status: record.metadata.status.clone(),
            extension,
            aliases,
            facets: record.facets.clone(),
            metadata,
            body: markdown.to_owned(),
        })
    }
}

pub fn default_index_path(vault_root: &Path) -> PathBuf {
    let root = vault_root
        .canonicalize()
        .unwrap_or_else(|_| vault_root.to_path_buf());
    let hash = blake3::hash(root.to_string_lossy().as_bytes());
    cache_base_dir()
        .join("kataan")
        .join("search")
        .join(&hash.to_hex()[..16])
        .join("search.sqlite")
}

fn cache_base_dir() -> PathBuf {
    if let Some(path) = std::env::var_os("XDG_CACHE_HOME") {
        return PathBuf::from(path);
    }
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".cache");
    }
    std::env::temp_dir()
}

fn fts_query_for(query: &str) -> Option<String> {
    let terms = query
        .split(|character: char| !character.is_alphanumeric() && character != '_')
        .filter(|term| !term.trim().is_empty())
        .map(|term| format!("\"{}\"", term.replace('"', "\"\"")))
        .collect::<Vec<_>>();

    (!terms.is_empty()).then(|| terms.join(" "))
}

fn blank_as_none(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|trimmed| !trimmed.is_empty())
}

fn first_markdown_heading(markdown: &str) -> Option<String> {
    markdown.lines().find_map(|line| {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') {
            return None;
        }
        let title = trimmed.trim_start_matches('#').trim();
        (!title.is_empty()).then(|| title.to_owned())
    })
}

fn metadata_text(record: &DocumentRecord) -> String {
    let mut parts = vec![
        record.metadata.r#type.clone(),
        record.metadata.markdown.clone(),
    ];

    if let Some(status) = &record.metadata.status {
        parts.push(status.clone());
    }
    if let Some(created_by) = &record.metadata.created_by {
        parts.push(created_by.clone());
    }
    if let Some(last_updated_by) = &record.metadata.last_updated_by {
        parts.push(last_updated_by.clone());
    }

    for alias in &record.metadata.aliases {
        parts.push(alias.clone());
    }
    for label in &record.metadata.labels {
        parts.push(label.clone());
    }
    for ancestor in &record.ancestors {
        parts.push(ancestor.clone());
    }
    for facet in &record.facets {
        parts.push(facet.clone());
    }
    for (predicate, targets) in &record.metadata.edges {
        parts.push(predicate.clone());
        parts.extend(targets.iter().cloned());
    }

    dedupe_preserve_order(parts).join(" ")
}

fn dedupe_preserve_order(values: Vec<String>) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut deduped = Vec::new();
    for value in values {
        if !value.trim().is_empty() && seen.insert(value.clone()) {
            deduped.push(value);
        }
    }
    deduped
}

#[cfg(test)]
mod cache_tests;
#[cfg(test)]
mod tests;

/// Index entries for every file in the vault that is not part of a document.
///
/// A document's Markdown and TOML are already indexed as the document, so they
/// are excluded here rather than counted twice. Everything else is a file: the
/// PDFs, the source, the JSON records — roughly half the text in a working
/// vault, and none of it was searchable.
fn file_items(loaded: &LoadedVault) -> Result<Vec<SearchItem>> {
    let ignore = kataan_core::scan::ScanIgnore::load(&loaded.root, &loaded.index.scan)?;
    let artifacts = kataan_core::ignore::VaultIgnore::load(&loaded.root)?;
    let owned: std::collections::BTreeSet<PathBuf> = loaded
        .documents
        .values()
        .flat_map(|record| [record.markdown_path.clone(), record.toml_path.clone()])
        .collect();

    let mut items = Vec::new();
    for relative in kataan_core::walk::vault_files(&loaded.root, &ignore)? {
        let full = loaded.root.join(&relative);
        // Apply serving visibility in addition to scan exclusions. Combining
        // the pattern lists would let one policy's negations undo the other.
        if artifacts.should_ignore_path(&full)
            || owned.contains(&full)
            || !files::is_indexable(&relative)
        {
            continue;
        }
        // Read the head of the file, not all of it: one generated blob should
        // not be able to dominate the index.
        let Ok(metadata) = std::fs::metadata(&full) else {
            continue;
        };
        if metadata.len() > files::MAX_INDEXED_FILE_BYTES {
            continue;
        }
        // Binary content that slipped past the extension check reads as invalid
        // UTF-8; skipping is better than indexing mojibake.
        let Ok(body) = std::fs::read_to_string(&full) else {
            continue;
        };
        items.push(SearchItem::from_file(&relative, body));
    }
    Ok(items)
}

/// Every folder id above `id`, nearest first.
///
/// A folder's canonical id is its path with no `/index` suffix, so these are
/// simply the ancestors of the document's own id.
fn ancestor_ids(id: &kataan_core::id::CanonicalId) -> Vec<kataan_core::id::CanonicalId> {
    let mut ancestors = Vec::new();
    let mut parts: Vec<&str> = id.as_str().split('/').collect();
    parts.pop();
    while !parts.is_empty() {
        if let Ok(parsed) = kataan_core::id::CanonicalId::parse(parts.join("/")) {
            ancestors.push(parsed);
        }
        parts.pop();
    }
    ancestors
}
