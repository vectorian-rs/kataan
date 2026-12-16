//! Observations local to this HTTP process. A prior SQLite timestamp does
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
    index: kataan_search::SearchStatus,
    state: SearchState,
    reason: Option<&'static str>,
    action: Option<&'static str>,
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

    pub fn status(&self, index: kataan_search::SearchStatus) -> SearchStatus {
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
