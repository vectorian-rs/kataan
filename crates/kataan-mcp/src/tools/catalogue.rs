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
            "Find candidates by name, alias or a few distinctive words. All terms must match. Start with limit 5 and compact true, then fetch the relevant ids. Use documents for known ids, relationships or structured lists.",
            schema_for::<super::args::SearchArgs>(),
        ),
        tool(
            "get_document",
            "Fetch one document's metadata and Markdown body by canonical id.",
            schema_for::<super::args::IdArgs>(),
        ),
        tool(
            "documents",
            "List or batch-fetch documents. Replaces fetching ids one at a time. All filters optional; an empty query lists the vault. Returns metadata by default — ask for markdown only when you need bodies, since each one is a file read. Matching more documents than `limit` is an error, not a truncation: narrow the query or page with `offset`.",
            // Generated from `DocumentQuery` rather than written out here. The
            // hand-written copy carried thirteen property descriptions that had
            // to track the struct by hand, and had already drifted from it in
            // shape — it described `linked_to` as flat while the type nested it.
            schema_for::<kataan_core::query::DocumentQuery>(),
        ),
        tool(
            "list_folders",
            "List root type-to-folder mappings, not all allowed locations. Types may also have patterns and local folder claims.",
            schema_for::<super::args::NoArgs>(),
        ),
        tool(
            "get_folder",
            "List the documents and subfolders contained directly under a folder id.",
            schema_for::<super::args::IdArgs>(),
        ),
        tool(
            "resolve_path",
            "Resolve a filesystem path to a canonical document id. Accepts either file of a document pair (notes/x.md, notes/x.toml), a folder's index (resolves to the folder id), or the extensionless form. Use when you have a path from outside kataan and need an id for the other tools. Returns {id, folder, type_folder, is_folder_index} — the same shape the HTTP API returns.",
            schema_for::<super::args::PathArgs>(),
        ),
        tool(
            "schema",
            "Describe what a document of some kind must contain. Pass one of kataan's own kinds (document, folder-index, vault, type-definition, ontology, edge-predicate) or, more usefully, one of this vault's document types (person, project, ...) — that returns the type's `[nodes.*]` declaration: which fields are required, and what type each must be. The write boundary enforces exactly this, so checking here is how you avoid a rejected write.",
            schema_for::<super::args::SchemaArgs>(),
        ),
        tool(
            "ontology",
            "Discover types, folder patterns, counts, fields and allowed relationships (not actual edges). Use for unfamiliar predicates; schema is smaller for one type. Folder-local type_folders claims are not listed. No need before routine reads.",
            schema_for::<super::args::NoArgs>(),
        ),
        tool("vault_info", "Return the vault configuration (index).", schema_for::<super::args::NoArgs>()),
        tool(
            "neighbors",
            "What a document is connected to, grouped by predicate and hydrated with each neighbor's type/title/status. Incoming edges use the ontology's inverse predicate, so this answers questions `get_document` cannot, e.g. \"who works at this organization\". Prefer this over `subgraph` for a single document.",
            schema_for::<super::args::NeighborsArgs>(),
        ),
        tool(
            "subgraph",
            "Export nodes and links for the whole vault in one call. Each edge appears once, in the direction it was authored. Expensive in context — a mid-sized vault is tens of thousands of tokens — so it refuses above 200 nodes rather than flooding you: filter by types/predicates, raise `limit` if you truly want the lot, and prefer `neighbors` when you only need one document's connections.",
            schema_for::<super::args::SubgraphArgs>(),
        ),
        tool(
            "create_document",
            "Create a new document. Returns its canonical id. The vault is revalidated and reindexed.",
            schema_for::<super::args::CreateArgs>(),
        ),
        tool(
            "update_document",
            "Update a document's body and/or metadata. Omitted fields are left unchanged.",
            schema_for::<super::args::UpdateArgs>(),
        ),
        tool(
            "add_edge",
            "Add an ontology-validated edge source --predicate--> target.",
            schema_for::<super::args::EdgeArgs>(),
        ),
        tool(
            "remove_edge",
            "Remove the edge source --predicate--> target. Not ontology-validated: an edge worth removing is often one the ontology now forbids, or whose target is gone. Removing an edge that is not there succeeds and changes nothing.",
            schema_for::<super::args::EdgeArgs>(),
        ),
        tool(
            "replace_edges_for_predicate",
            "Set the complete list of targets for one predicate on one source, replacing whatever was there. Every new target is ontology-validated. An empty list removes the predicate. Use this to correct a wrong edge in one write.",
            schema_for::<super::args::ReplaceEdgesArgs>(),
        ),
    ])
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({ "name": name, "description": description, "inputSchema": input_schema })
}

/// A tool's `inputSchema`, taken from the type the tool deserializes.
///
/// One definition instead of two: the doc comments on the struct become the
/// descriptions an agent reads, so a field cannot be added without one.
fn schema_for<T: schemars::JsonSchema>() -> Value {
    serde_json::to_value(schema_for!(T)).expect("schema serializes")
}
