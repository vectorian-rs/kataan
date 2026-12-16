//! Wire projections shared by HTTP and MCP. Full responses keep their original shape.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::{
    ontology::type_allowed,
    query::Subgraph,
    schema::{ontology_response, OntologyEdge, OntologyResponse},
    vault::LoadedVault,
    Error, Result,
};

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct OntologyQuery {
    /// Type and predicate names only.
    #[serde(default)]
    pub summary: bool,
    /// One declared predicate, not its inverse label.
    #[serde(
        default,
        deserialize_with = "crate::wire::present_or_absent",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub predicate: Option<String>,
    /// Rules allowing this type at either endpoint.
    #[serde(
        default,
        deserialize_with = "crate::wire::present_or_absent",
        skip_serializing_if = "Option::is_none"
    )]
    #[schemars(with = "String")]
    pub relationships_for: Option<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct OntologySummary {
    pub types: Vec<String>,
    pub predicates: Vec<String>,
}

#[derive(Serialize, JsonSchema)]
pub struct RelationshipRules {
    pub edges: Vec<OntologyEdge>,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum OntologyView {
    Full(OntologyResponse),
    Summary(OntologySummary),
    Predicate(OntologyEdge),
    Rules(RelationshipRules),
}

impl OntologyQuery {
    pub fn resolve(self, vault: &LoadedVault) -> Result<OntologyView> {
        let model = ontology_response(vault);
        match (self.summary, self.predicate, self.relationships_for) {
            (false, None, None) => Ok(OntologyView::Full(model)),
            (true, None, None) => Ok(OntologyView::Summary(OntologySummary {
                types: model.types.into_iter().map(|t| t.name).collect(),
                predicates: model.edges.into_iter().map(|e| e.predicate).collect(),
            })),
            (false, Some(name), None) => model
                .edges
                .into_iter()
                .find(|e| e.predicate == name)
                .map(OntologyView::Predicate)
                .ok_or_else(|| {
                    Error::InvalidRequest(format!("unknown declared predicate `{name}`"))
                }),
            (false, None, Some(kind)) => {
                if !model.types.iter().any(|t| t.name == kind) {
                    return Err(Error::InvalidRequest(format!(
                        "unknown document type `{kind}`"
                    )));
                }
                let allows = |types: &[String]| type_allowed(types, &kind, &vault.type_registry);
                let edges = model
                    .edges
                    .into_iter()
                    .filter(|e| allows(&e.from) || allows(&e.to))
                    .collect();
                Ok(OntologyView::Rules(RelationshipRules { edges }))
            }
            _ => Err(Error::InvalidRequest(
                "choose one of summary, predicate or relationships_for".into(),
            )),
        }
    }
}

#[derive(Serialize, JsonSchema)]
pub struct GraphSummary {
    pub node_count: usize,
    pub link_count: usize,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum GraphView {
    Full(Subgraph),
    Summary(GraphSummary),
}

impl Subgraph {
    /// Project only after the normal export has applied both ceilings and filters.
    pub fn into_view(self, summary: bool) -> GraphView {
        if summary {
            GraphView::Summary(GraphSummary {
                node_count: self.nodes.len(),
                link_count: self.links.len(),
            })
        } else {
            GraphView::Full(self)
        }
    }
}
