//! What the tools are, as MCP sees them: names, descriptions and input schemas.
//!
//! Separate from the implementations because this is the part an agent
//! actually reads. A description here is not documentation — it is the only
//! thing steering a model towards `neighbors` instead of a whole-vault
//! `subgraph`, so it is worth editing as carefully as the code it describes.

use schemars::schema_for;
use serde_json::{json, Value};

/// The tool catalogue returned by `tools/list`, with JSON Schema for each input.
pub fn list() -> Value {
    json!([
        tool(
            "search",
            "Find candidates by name or phrase. All terms must match. Start with limit 5, then fetch ids with documents. Set compact false for aggregate facets.",
            schema_for::<kataan_search::SearchQuery>(),
        ),
        tool(
            "get_document",
            "Fetch one document's metadata and Markdown body by canonical id.",
            schema_for::<super::args::IdArgs>(),
        ),
        tool(
            "documents",
            "Filter documents or batch-fetch ids in order. For known links use linked_to. Check missing and total; page via limit and offset.",
            // Generated from `DocumentQuery` rather than written out here. The
            // hand-written copy carried thirteen property descriptions that had
            // to track the struct by hand, and had already drifted from it in
            // shape — it described `linked_to` as flat while the type nested it.
            schema_for::<kataan_core::query::DocumentQuery>(),
        ),
        tool(
            "list_folders",
            "Root type mappings only; local claims and patterns may allow other locations.",
            schema_for::<super::args::NoArgs>(),
        ),
        tool(
            "get_folder",
            "List immediate documents, folders and file paths.",
            schema_for::<super::args::IdArgs>(),
        ),
        tool(
            "resolve_path",
            "Convert a Markdown, TOML or extensionless path to a canonical id. Folder indexes resolve to the folder id.",
            schema_for::<super::args::PathArgs>(),
        ),
        tool(
            "schema",
            "Get field rules and a TOML template for a vault type or built-in kind.",
            schema_for::<super::args::SchemaArgs>(),
        ),
        tool(
            "ontology",
            "Allowed rules, not recorded edges. Choose summary, predicate or relationships_for. Omit all for the full model.",
            schema_for::<kataan_core::views::OntologyQuery>(),
        ),
        tool("vault_info", "Return the vault configuration (index).", schema_for::<super::args::NoArgs>()),
        tool(
            "neighbors",
            "Connections of one id grouped by predicate. Incoming uses the inverse name if declared. For bodies use documents.",
            schema_for::<super::args::NeighborsArgs>(),
        ),
        tool(
            "subgraph",
            "Graph export. Prefer neighbors for one id or summary for counts. Types filter nodes; predicates filter links only.",
            schema_for::<super::args::SubgraphArgs>(),
        ),
        tool("capabilities", "Version, read-only mode and tool names.", schema_for::<super::args::NoArgs>()),
        tool("search_status", "Check index against disk; may scan the vault.", schema_for::<super::args::NoArgs>()),
        tool("search_reindex", "Rebuild search only, not vault files.", schema_for::<super::args::NoArgs>()),
        tool("validate", "Check vault integrity without repair.", schema_for::<super::args::NoArgs>()),
        tool("read_file", "Standalone UTF-8 text up to 1 MiB. Read 4096 bytes; continue at next_offset.", schema_for::<super::files::ReadFile>()),
        tool(
            "create_document",
            "Create a new document. Returns its canonical id. The vault is revalidated and reindexed.",
            schema_for::<kataan_core::mutate::NewDocument>(),
        ),
        tool(
            "update_document",
            "Update a document's body and/or metadata. Pass expected_revision from get_document to detect intervening edits. Omitted fields are left unchanged.",
            schema_for::<super::args::UpdateArgs>(),
        ),
        tool(
            "add_edge",
            "Add an ontology-validated edge source --predicate--> target.",
            schema_for::<super::args::EdgeArgs>(),
        ),
        tool(
            "remove_edge",
            "Remove an edge even if no longer allowed. Missing edges are a no-op.",
            schema_for::<super::args::EdgeArgs>(),
        ),
        tool(
            "replace_edges_for_predicate",
            "Replace all targets of a predicate on one source. Empty removes it. New edges must be allowed.",
            schema_for::<super::args::ReplaceEdgesArgs>(),
        ),
    ])
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": input_schema })
}

/// A tool's `inputSchema`, taken from the type the tool deserializes.
///
/// Field doc comments become the descriptions an agent reads.
fn schema_for<T: schemars::JsonSchema>() -> Value {
    let mut schema = schema_for!(T);
    // The tool already has a name and a description. Do not send the Rust
    // type name and internal design notes too. Keep all field constraints.
    schema.schema.metadata = None;
    // All tool inputs use the same dialect. Avoid repeating its URI per tool.
    schema.meta_schema = None;
    serde_json::to_value(schema).expect("schema serializes")
}
