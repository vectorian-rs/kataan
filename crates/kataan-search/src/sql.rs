//! The SQLite layer: schema, statements, and the row shapes they produce.
//!
//! Kept apart from `SearchIndex` so the policy — what a query means, when the
//! index is stale, what a write refreshes — reads without the SQL it is
//! expressed in, and so the FTS and non-FTS variants of each query sit next to
//! each other where their difference is visible.

use std::collections::BTreeMap;

use anyhow::Context;
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::{blank_as_none, Kind, Result, SearchFacetCount, SearchItem, SearchQuery, SearchResult};

/// Pragmas for every freshly-opened connection: WAL so readers never block on
/// the reindex writer, and a busy timeout so concurrent writers wait-and-retry
/// instead of failing immediately with `SQLITE_BUSY`.
pub(crate) fn configure_connection(connection: &Connection) -> Result<()> {
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    connection.query_row("PRAGMA journal_mode = WAL;", [], |_row| Ok(()))?;
    Ok(())
}

/// Shared preparation for reads and writes; normal access never resets tables.
pub(crate) fn prepare_cache(connection: &Connection) -> Result<()> {
    create_schema(connection)?;
    ensure_artifact_policy(connection)
}

/// Full rebuild may recover a malformed derived schema or refused migration,
/// but contention/I/O/open failures say nothing about cache compatibility.
pub(crate) fn prepare_reindex(connection: &mut Connection) -> Result<()> {
    if let Err(error) = prepare_cache(connection) {
        if !is_recoverable_preparation_error(&error) {
            return Err(error);
        }
        // Commit safe empty state before fallible population. Otherwise a
        // rollback could resurrect private snippets from the incompatible cache.
        let transaction = connection.transaction()?;
        reset_schema(&transaction)?;
        set_artifact_policy(&transaction)?;
        transaction.commit()?;
    }
    Ok(())
}

/// These codes apply only to our fixed schema/migration SQL: missing columns or
/// schema objects, a stale schema, or a trigger refusing policy retirement.
/// Use extended codes so SQLITE_ERROR_RETRY (among others) does not inherit
/// permission from its primary SQLITE_ERROR code. Unrecognised errors propagate.
pub(crate) fn is_recoverable_preparation_error(error: &anyhow::Error) -> bool {
    use rusqlite::{ffi, Error};
    match error.downcast_ref::<Error>() {
        Some(Error::SqliteFailure(code, _)) | Some(Error::SqlInputError { error: code, .. }) => {
            matches!(
                code.extended_code.get(),
                ffi::SQLITE_ERROR | ffi::SQLITE_SCHEMA | ffi::SQLITE_CONSTRAINT_TRIGGER
            )
        }
        _ => false,
    }
}

const ARTIFACT_POLICY_KEY: &str = "artifact_ignore_policy";
const ARTIFACT_POLICY: &str = "standalone-v2";

/// Old file rows may contain text now hidden by the serving policy. Retire them
/// before any read or incremental write, even when a startup rebuild fails.
/// Documents/folders are a separate policy and remain searchable. Allowed files
/// return on the next ordinary reindex, not an implicit vault scan on every read.
pub(crate) fn ensure_artifact_policy(connection: &Connection) -> Result<()> {
    let current = |connection: &Connection| -> Result<bool> {
        Ok(metadata_value(connection, ARTIFACT_POLICY_KEY)?.as_deref() == Some(ARTIFACT_POLICY))
    };
    if current(connection)? {
        return Ok(());
    }
    let transaction =
        rusqlite::Transaction::new_unchecked(connection, rusqlite::TransactionBehavior::Immediate)?;
    // Another connection may have upgraded/reindexed while we waited for it.
    if !current(&transaction)? {
        transaction.execute_batch(
            "DELETE FROM search_fts WHERE item_key IN
               (SELECT item_key FROM search_items WHERE kind = 'file');
             DELETE FROM search_facets WHERE item_key IN
               (SELECT item_key FROM search_items WHERE kind = 'file');
             DELETE FROM search_items WHERE kind = 'file';",
        )?;
        set_artifact_policy(&transaction)?;
    }
    transaction.commit()?;
    Ok(())
}

pub(crate) fn set_artifact_policy(connection: &Connection) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO search_metadata(key, value) VALUES (?1, ?2)",
        params![ARTIFACT_POLICY_KEY, ARTIFACT_POLICY],
    )?;
    Ok(())
}

/// One row as SQLite hands it back, before its `kind` has been recognised.
#[derive(Debug, Clone)]
pub(crate) struct SearchRow {
    pub(crate) item_key: String,
    pub(crate) kind: String,
    pub(crate) id: Option<String>,
    pub(crate) path: String,
    pub(crate) title: Option<String>,
    pub(crate) type_name: Option<String>,
    pub(crate) status: Option<String>,
    pub(crate) extension: Option<String>,
    pub(crate) snippet: Option<String>,
    pub(crate) score: f64,
}

impl SearchRow {
    /// Fails on a `kind` this build does not know, rather than passing the
    /// string through. The index is this crate's own cache, so an unknown value
    /// is a stale schema or a corrupt database — and the alternative is a
    /// result the web client then refuses at its own boundary, much further
    /// from the cause.
    pub(crate) fn into_result(self, facets: Vec<String>) -> Result<SearchResult> {
        let kind = Kind::from_str(&self.kind).with_context(|| {
            format!(
                "search index holds an unknown item kind `{}` for `{}`; \
                 rebuild the index with `kataan-cli search reindex`",
                self.kind, self.path
            )
        })?;
        Ok(SearchResult {
            kind,
            id: self.id,
            path: self.path,
            title: self.title,
            r#type: self.type_name,
            status: self.status,
            extension: self.extension,
            facets,
            snippet: self.snippet,
            score: self.score,
        })
    }
}

#[derive(Debug)]
pub(crate) struct SearchFilters<'a> {
    pub(crate) kind: Option<&'a str>,
    pub(crate) types: Option<String>,
    pub(crate) status: Option<&'a str>,
    pub(crate) facet: Option<&'a str>,
    pub(crate) path_prefix: Option<&'a str>,
}

impl<'a> SearchFilters<'a> {
    /// The bindings for [`SEARCH_FILTER_SQL`], in one place.
    ///
    /// Four queries embed that clause — the two result queries and the two
    /// facet-count queries — and each was restating the same five bindings.
    /// Adding a filter meant editing five places, four of them silently
    /// optional.
    pub(crate) fn params(&self) -> Vec<(&'static str, &dyn rusqlite::ToSql)> {
        vec![
            (":kind", &self.kind),
            (":types", &self.types),
            (":status", &self.status),
            (":facet", &self.facet),
            (":path_prefix", &self.path_prefix),
        ]
    }

    pub(crate) fn from_query(
        query: &'a SearchQuery,
        registry: Option<&kataan_core::types::TypeRegistry>,
    ) -> Result<Self> {
        // Bind a single JSON array, not SQL fragments or one placeholder per
        // descendant. The same predicate runs before both paging and counts.
        let kind = query.type_filter.as_deref();
        let types = match query.include_subtypes {
            Some(include) => {
                let registry = registry.context("include_subtypes requires a type registry")?;
                Some(serde_json::to_string(
                    &registry.lookup_types(kind, include)?,
                )?)
            }
            None => blank_as_none(kind)
                .map(|name| serde_json::to_string(&[name]))
                .transpose()?,
        };
        Ok(Self {
            kind: blank_as_none(query.kind.as_deref()),
            types,
            status: blank_as_none(query.status.as_deref()),
            facet: blank_as_none(query.facet.as_deref()),
            path_prefix: query
                .path_prefix
                .as_deref()
                .map(kataan_core::wire::path_prefix),
        })
    }
}

pub(crate) const SEARCH_FILTER_SQL: &str = "\
           AND (:kind IS NULL OR i.kind = :kind)
           AND (:types IS NULL OR i.type IN (SELECT value FROM json_each(:types)))
           AND (:status IS NULL OR i.status = :status)
           AND (:facet IS NULL OR EXISTS (
             SELECT 1 FROM search_facets sf
             WHERE sf.item_key = i.item_key AND sf.facet = :facet
           ))
           AND (
             :path_prefix IS NULL
             OR i.path = :path_prefix
             OR i.id = :path_prefix
             OR instr(i.path, :path_prefix || '/') = 1
           )";

/// Replace derived tables without querying their old columns. Call inside a
/// transaction so a failure cannot publish a partially replaced schema.
pub(crate) fn reset_schema(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "DROP TABLE IF EXISTS search_fts;
         DROP TABLE IF EXISTS search_facets;
         DROP TABLE IF EXISTS search_items;
         DROP TABLE IF EXISTS search_metadata;",
    )?;
    create_schema(connection)
}

pub(crate) fn create_schema(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS search_items (
           item_key TEXT PRIMARY KEY,
           kind TEXT NOT NULL,
           id TEXT,
           path TEXT NOT NULL,
           title TEXT,
           type TEXT,
           status TEXT,
           extension TEXT
         );

         CREATE TABLE IF NOT EXISTS search_facets (
           item_key TEXT NOT NULL,
           facet TEXT NOT NULL,
           PRIMARY KEY (item_key, facet)
         );

         CREATE INDEX IF NOT EXISTS search_items_kind_idx ON search_items(kind);
         CREATE INDEX IF NOT EXISTS search_items_type_idx ON search_items(type);
         CREATE INDEX IF NOT EXISTS search_items_status_idx ON search_items(status);
         CREATE INDEX IF NOT EXISTS search_items_path_idx ON search_items(path);
         CREATE INDEX IF NOT EXISTS search_facets_facet_idx ON search_facets(facet);

         CREATE TABLE IF NOT EXISTS search_metadata (
           key TEXT PRIMARY KEY,
           value TEXT NOT NULL
         );

         CREATE VIRTUAL TABLE IF NOT EXISTS search_fts USING fts5(
           item_key UNINDEXED,
           title,
           path,
           aliases,
           facets,
           metadata,
           body,
           tokenize = 'unicode61 remove_diacritics 2'
         );",
    )?;
    Ok(())
}

/// Remove every row for one `item_key`, across all three tables that carry it.
/// `last_indexed_at`, or `None` when the index has never been built.
pub(crate) fn read_last_indexed_at(connection: &Connection) -> Result<Option<String>> {
    Ok(connection
        .query_row(
            "SELECT value FROM search_metadata WHERE key = 'last_indexed_at'",
            [],
            |row| row.get::<_, String>(0),
        )
        .optional()?)
}

pub(crate) fn set_last_indexed_at(connection: &Connection, indexed_at: &str) -> Result<()> {
    connection.execute(
        "INSERT OR REPLACE INTO search_metadata(key, value) VALUES ('last_indexed_at', ?1)",
        params![indexed_at],
    )?;
    Ok(())
}

pub(crate) fn delete_item(connection: &Connection, item_key: &str) -> Result<()> {
    for statement in [
        "DELETE FROM search_fts WHERE item_key = ?1",
        "DELETE FROM search_facets WHERE item_key = ?1",
        "DELETE FROM search_items WHERE item_key = ?1",
    ] {
        connection
            .prepare_cached(statement)?
            .execute(params![item_key])?;
    }
    Ok(())
}

pub(crate) fn insert_item(connection: &Connection, item: &SearchItem) -> Result<()> {
    connection
        .prepare_cached(
            "INSERT INTO search_items(
               item_key, kind, id, path, title, type, status, extension
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            &item.item_key,
            item.kind.as_str(),
            item.id.as_deref(),
            &item.path,
            item.title.as_deref(),
            item.type_name.as_deref(),
            item.status.as_deref(),
            item.extension.as_deref(),
        ])?;

    let facet_text = item.facets.join(" ");
    connection
        .prepare_cached(
            "INSERT INTO search_fts(item_key, title, path, aliases, facets, metadata, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        )?
        .execute(params![
            &item.item_key,
            item.title.as_deref(),
            &item.path,
            &item.aliases,
            &facet_text,
            &item.metadata,
            &item.body,
        ])?;

    let mut facet_statement = connection
        .prepare_cached("INSERT OR IGNORE INTO search_facets(item_key, facet) VALUES (?1, ?2)")?;
    for facet in &item.facets {
        facet_statement.execute(params![&item.item_key, facet])?;
    }

    Ok(())
}

pub(crate) fn search_fts(
    connection: &Connection,
    fts_query: &str,
    filters: &SearchFilters<'_>,
    limit: usize,
    offset: usize,
) -> Result<Vec<SearchRow>> {
    let sql = format!(
        "SELECT
           i.item_key,
           i.kind,
           i.id,
           i.path,
           i.title,
           i.type,
           i.status,
           i.extension,
           snippet(search_fts, -1, '<mark>', '</mark>', '…', 24) AS snippet,
           bm25(search_fts, 0.0, 5.0, 3.0, 4.0, 3.0, 2.0, 1.0) AS rank
         FROM search_fts
         JOIN search_items i ON i.item_key = search_fts.item_key
         WHERE search_fts MATCH :fts_query
{SEARCH_FILTER_SQL}
         ORDER BY rank ASC, i.path ASC
         LIMIT :limit OFFSET :offset"
    );
    let mut statement = connection.prepare(&sql)?;

    let (limit, offset) = (limit as i64, offset as i64);
    let mut params = filters.params();
    params.push((":fts_query", &fts_query));
    params.push((":limit", &limit));
    params.push((":offset", &offset));

    let rows = statement.query_map(params.as_slice(), search_row_from_fts)?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub(crate) fn search_filtered(
    connection: &Connection,
    filters: &SearchFilters<'_>,
    limit: usize,
    offset: usize,
) -> Result<Vec<SearchRow>> {
    let sql = format!(
        "SELECT
           i.item_key,
           i.kind,
           i.id,
           i.path,
           i.title,
           i.type,
           i.status,
           i.extension
         FROM search_items i
         WHERE 1 = 1
{SEARCH_FILTER_SQL}
         ORDER BY COALESCE(i.title, i.path) ASC, i.path ASC
         LIMIT :limit OFFSET :offset"
    );
    let mut statement = connection.prepare(&sql)?;

    let (limit, offset) = (limit as i64, offset as i64);
    let mut params = filters.params();
    params.push((":limit", &limit));
    params.push((":offset", &offset));

    let rows = statement.query_map(params.as_slice(), search_row_without_snippet)?;

    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(Into::into)
}

pub(crate) fn search_row_from_fts(row: &Row<'_>) -> rusqlite::Result<SearchRow> {
    let snippet = row.get(8)?;
    let rank: f64 = row.get(9)?;
    search_row(row, snippet, -rank)
}

pub(crate) fn search_row_without_snippet(row: &Row<'_>) -> rusqlite::Result<SearchRow> {
    search_row(row, None, 0.0)
}

pub(crate) fn search_row(
    row: &Row<'_>,
    snippet: Option<String>,
    score: f64,
) -> rusqlite::Result<SearchRow> {
    Ok(SearchRow {
        item_key: row.get(0)?,
        kind: row.get(1)?,
        id: row.get(2)?,
        path: row.get(3)?,
        title: row.get(4)?,
        type_name: row.get(5)?,
        status: row.get(6)?,
        extension: row.get(7)?,
        snippet,
        score,
    })
}

pub(crate) fn facets_for_item(connection: &Connection, item_key: &str) -> Result<Vec<String>> {
    let mut statement = connection
        .prepare_cached("SELECT facet FROM search_facets WHERE item_key = ?1 ORDER BY facet ASC")?;
    let facets = statement
        .query_map(params![item_key], |row| row.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(facets)
}

/// Facet counts over every document the query matches, for the keyword path.
pub(crate) fn facet_counts_fts(
    connection: &Connection,
    fts_query: &str,
    filters: &SearchFilters<'_>,
) -> Result<Vec<SearchFacetCount>> {
    let sql = format!(
        "SELECT f.facet, COUNT(*) AS hits
         FROM search_fts
         JOIN search_items i ON i.item_key = search_fts.item_key
         JOIN search_facets f ON f.item_key = i.item_key
         WHERE search_fts MATCH :fts_query
{SEARCH_FILTER_SQL}
         GROUP BY f.facet
         ORDER BY hits DESC, f.facet ASC"
    );
    let mut params = filters.params();
    params.push((":fts_query", &fts_query));
    collect_facet_counts(connection, &sql, params.as_slice())
}

/// The same, for a filtered listing with no query text.
pub(crate) fn facet_counts_filtered(
    connection: &Connection,
    filters: &SearchFilters<'_>,
) -> Result<Vec<SearchFacetCount>> {
    let sql = format!(
        "SELECT f.facet, COUNT(*) AS hits
         FROM search_items i
         JOIN search_facets f ON f.item_key = i.item_key
         WHERE 1 = 1
{SEARCH_FILTER_SQL}
         GROUP BY f.facet
         ORDER BY hits DESC, f.facet ASC"
    );
    collect_facet_counts(connection, &sql, filters.params().as_slice())
}

#[cfg(test)]
thread_local! {pub(crate) static COUNT_QUERIES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };}

pub(crate) fn collect_facet_counts(
    connection: &Connection,
    sql: &str,
    params: &[(&str, &dyn rusqlite::ToSql)],
) -> Result<Vec<SearchFacetCount>> {
    let mut statement = connection.prepare(sql)?;
    #[cfg(test)]
    COUNT_QUERIES.set(COUNT_QUERIES.get() + 1);
    let rows = statement.query_map(params, |row| {
        Ok(SearchFacetCount {
            facet: row.get(0)?,
            count: row.get::<_, i64>(1)? as usize,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub(crate) fn count_by_kind(connection: &Connection) -> Result<BTreeMap<String, usize>> {
    let mut statement =
        connection.prepare("SELECT kind, COUNT(*) FROM search_items GROUP BY kind")?;
    let rows = statement.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? as usize))
    })?;
    let mut counts = BTreeMap::new();
    for row in rows {
        let (kind, count) = row?;
        counts.insert(kind, count);
    }
    Ok(counts)
}

pub(crate) fn metadata_value(connection: &Connection, key: &str) -> Result<Option<String>> {
    connection
        .query_row(
            "SELECT value FROM search_metadata WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .optional()
        .map_err(Into::into)
}
