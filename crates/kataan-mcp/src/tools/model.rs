//! Allowed relationships (ontology) and recorded relationships (subgraph).
use super::{parse_args, to_json, SubgraphArgs};
use anyhow::Result;
use kataan_core::{query, vault::LoadedVault, views::OntologyQuery};
use serde_json::Value;
use std::path::Path;

pub(super) fn ontology(vault: &Path, args: &Value) -> Result<String> {
    let request: OntologyQuery = parse_args("ontology", args)?;
    to_json(&request.resolve(&LoadedVault::load(vault)?)?)
}

// A lookup should not accidentally export an entire vault. Counts contain no
// document data, so only those can use the larger core ceiling by default.
const DEFAULT_EXPORT_NODES: usize = 200;

pub(super) fn subgraph(vault: &Path, args: &Value) -> Result<String> {
    let request: SubgraphArgs = parse_args("subgraph", args)?;
    let loaded = LoadedVault::load(vault)?;
    let limit = request
        .limit
        .or((!request.summary).then_some(DEFAULT_EXPORT_NODES));
    let graph = query::subgraph(&loaded, &request.types, &request.predicates, limit)?;
    to_json(&graph.into_view(request.summary))
}
