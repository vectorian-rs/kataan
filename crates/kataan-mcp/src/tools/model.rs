//! Allowed relationships (ontology) and recorded relationships (subgraph).
use super::{parse_args, to_json, OntologyArgs, SubgraphArgs};
use anyhow::{anyhow, bail, Result};
use kataan_core::{ontology::type_allowed, query, schema::ontology_response, vault::LoadedVault};
use serde_json::{json, Value};
use std::path::Path;

pub(super) fn ontology(vault: &Path, args: &Value) -> Result<String> {
    let request: OntologyArgs = parse_args("ontology", args)?;
    let loaded = LoadedVault::load(vault)?;
    let model = ontology_response(&loaded);
    match (
        request.summary,
        request.predicate,
        request.relationships_for,
    ) {
        (false, None, None) => to_json(&model),
        (true, None, None) => to_json(&json!({
            "types": model.types.iter().map(|t| &t.name).collect::<Vec<_>>(),
            "predicates": model.edges.iter().map(|e| &e.predicate).collect::<Vec<_>>(),
        })),
        (false, Some(name), None) => {
            let rule = model
                .edges
                .iter()
                .find(|e| e.predicate == name)
                .ok_or_else(|| anyhow!("unknown declared predicate `{name}`"))?;
            to_json(rule)
        }
        (false, None, Some(kind)) => {
            if !model.types.iter().any(|t| t.name == kind) {
                bail!("unknown document type `{kind}`");
            }
            let allows = |types: &[String]| type_allowed(types, &kind, &loaded.type_registry);
            let edges: Vec<_> = model
                .edges
                .iter()
                .filter(|e| allows(&e.from) || allows(&e.to))
                .collect();
            to_json(&json!({"edges":edges}))
        }
        _ => bail!("choose one of summary, predicate or relationships_for"),
    }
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
    if request.summary {
        return to_json(&json!({"node_count":graph.nodes.len(), "link_count":graph.links.len()}));
    }
    to_json(&graph)
}
