use super::{list, to_json, LoadedVault, SearchIndex};
use anyhow::Result;
use kataan_search::freshness::Freshness;
use serde_json::{json, Value};
use std::path::Path;

pub struct Session<'a> {
    pub root: &'a Path,
    pub read_only: bool,
    pub(super) freshness: Freshness,
}

impl<'a> Session<'a> {
    pub fn new(root: &'a Path, read_only: bool) -> Self {
        Self {
            root,
            read_only,
            freshness: Freshness::default(),
        }
    }

    pub fn catalogue(&self) -> Value {
        let mut tools = list();
        if self.read_only {
            tools
                .as_array_mut()
                .expect("tool catalogue")
                .retain(|t| t["name"].as_str().is_some_and(crate::read_tool));
        }
        tools
    }

    pub(super) fn capabilities(&self) -> Result<String> {
        let catalogue = self.catalogue();
        let tools = catalogue
            .as_array()
            .unwrap()
            .iter()
            .map(|t| &t["name"])
            .collect::<Vec<_>>();
        to_json(&json!({"version":crate::SERVER_VERSION,"tools":tools,"read_only":self.read_only}))
    }

    pub fn reindex(
        &self,
        loaded: kataan_core::Result<LoadedVault>,
    ) -> Result<kataan_search::ReindexResponse> {
        let result = (|| {
            let loaded = loaded?;
            SearchIndex::at_default_path(self.root).reindex_loaded(&loaded)
        })();
        self.freshness.rebuilt(result.is_ok());
        result
    }

    pub(super) fn status(&self) -> Result<String> {
        to_json(
            &SearchIndex::at_default_path(self.root).checked_status(self.root, &self.freshness)?,
        )
    }
}
