//! Observations local to this process. A prior SQLite timestamp does
//! not prove that the vault stayed unchanged while the server was stopped.
use schemars::JsonSchema;
use serde::Serialize;
use std::sync::Mutex;

#[derive(Debug, Copy, Clone, Default, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SearchState {
    Missing,
    #[default]
    Unverified,
    Indexed,
    Stale,
    Failed,
}

#[derive(Serialize, JsonSchema)]
pub struct SearchStatus {
    #[serde(flatten)]
    index: crate::SearchStatus,
    state: SearchState,
    reason: Option<&'static str>,
    action: Option<&'static str>,
}

impl crate::SearchIndex {
    /// A standalone client has no watcher. On explicit status requests only,
    /// compare the current search projection with a single SQLite read snapshot.
    /// This is a source freshness check, not an FTS integrity check.
    pub fn checked_status(
        &self,
        root: &std::path::Path,
        freshness: &Freshness,
    ) -> anyhow::Result<SearchStatus> {
        if !self.path.try_exists()? {
            freshness.changed();
            return Ok(freshness.status(self.missing_status()));
        }
        // Unlike opening for search, observing status must not replace a corrupt cache.
        let mut connection = rusqlite::Connection::open_with_flags(
            &self.path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let transaction = connection.transaction()?;
        let index = self.status_from(&transaction)?;
        if index.last_indexed_at.is_none()
            || !Self::matches_vault(&transaction, root).unwrap_or(false)
        {
            freshness.changed();
        }
        Ok(freshness.status(index))
    }

    fn matches_vault(
        transaction: &rusqlite::Transaction,
        root: &std::path::Path,
    ) -> anyhow::Result<bool> {
        let loaded = &kataan_core::vault::LoadedVault::load(root)?;
        let mut statement = transaction.prepare(
            "SELECT i.item_key, i.kind, i.id, i.path, i.title, i.type, i.status, i.extension,
                    f.aliases, f.facets, f.metadata, f.body
             FROM search_fts f JOIN search_items i ON i.item_key=f.item_key",
        )?;
        let mut rows = statement.query([])?;
        let mut files = crate::file_items(loaded)?
            .into_iter()
            .map(|item| (item.item_key.clone(), item))
            .collect::<std::collections::BTreeMap<_, _>>();
        let mut documents = loaded
            .documents
            .keys()
            .collect::<std::collections::BTreeSet<_>>();
        while let Some(row) = rows.next()? {
            let key = row.get::<_, String>(0)?;
            let item = if let Some(id) = row.get::<_, Option<String>>(2)? {
                let id = kataan_core::id::CanonicalId::parse(&id)?;
                if !documents.remove(&id) {
                    return Ok(false);
                };
                crate::SearchItem::from_document_record(
                    loaded,
                    &loaded.documents[&id],
                    &loaded.read_markdown(&id)?,
                )?
            } else if let Some(file) = files.remove(&key) {
                file
            } else {
                return Ok(false);
            };
            if key != item.item_key
                || row.get::<_, String>(1)? != item.kind.as_str()
                || row.get::<_, String>(3)? != item.path
                || row.get::<_, Option<String>>(4)? != item.title
                || row.get::<_, Option<String>>(5)? != item.type_name
                || row.get::<_, Option<String>>(6)? != item.status
                || row.get::<_, Option<String>>(7)? != item.extension
                || row.get::<_, String>(8)? != item.aliases
                || row.get::<_, String>(9)? != item.facets.join(" ")
                || row.get::<_, String>(10)? != item.metadata
                || row.get::<_, String>(11)? != item.body
            {
                return Ok(false);
            }
        }
        Ok(documents.is_empty() && files.is_empty())
    }
}

#[derive(Debug, Default)]
pub struct Freshness(Mutex<SearchState>);

impl Freshness {
    pub fn changed(&self) {
        let mut state = self.0.lock().unwrap();
        if *state != SearchState::Failed {
            *state = SearchState::Stale;
        }
    }

    // Only a successful full rebuild can vouch for the entire index. An
    // unrelated incremental write must not erase a warning.
    pub fn rebuilt(&self, success: bool) {
        *self.0.lock().unwrap() = if success {
            SearchState::Indexed
        } else {
            SearchState::Failed
        };
    }

    pub fn status(&self, index: crate::SearchStatus) -> SearchStatus {
        let mut state = *self.0.lock().unwrap();
        if index.last_indexed_at.is_none() && state != SearchState::Failed {
            state = SearchState::Missing;
        }
        let reason = match state {
            SearchState::Missing => Some("not_indexed"),
            SearchState::Unverified => Some("existing_cache"),
            SearchState::Indexed => None,
            SearchState::Stale => Some("vault_changed"),
            SearchState::Failed => Some("index_refresh_failed"),
        };
        SearchStatus {
            index,
            state,
            reason,
            action: reason.map(|_| "reindex"),
        }
    }
}
