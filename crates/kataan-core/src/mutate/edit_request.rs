use crate::wire::present_or_absent;
use std::collections::BTreeMap;

/// Fields to change on an existing document. `None` leaves a field unchanged.
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
// Schemars keeps the outer object closed only if each flattened part is closed.
#[schemars(deny_unknown_fields)]
pub struct DocumentPatch {
    /// Opaque revision from get_document or GET /api/documents/{id}.
    /// Reject changes to either file, including edits that did not touch updated_at.
    #[serde(default, deserialize_with = "present_or_absent")]
    #[schemars(with = "String")]
    pub expected_revision: Option<String>,
    /// Timestamp-only check for older clients. Empty means no stamp expected.
    /// May be used with expected_revision; direct edits need not update this.
    #[serde(default)]
    pub expected_updated_at: Option<String>,
    /// Omit to keep, null to clear, or set a value.
    #[serde(default, deserialize_with = "present_or_absent")]
    pub status: Option<Option<String>>,
    /// Event date or instant. Omit to keep, null to clear.
    #[serde(default, deserialize_with = "present_or_absent")]
    pub occurred_at: Option<Option<String>>,
    #[serde(default)]
    pub aliases: Option<Vec<String>>,
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    #[serde(default)]
    pub actor: Option<String>,
    /// Set custom keys; null removes a key. Reserved keys are rejected.
    #[serde(default)]
    #[schemars(with = "BTreeMap<String, Option<serde_json::Value>>")]
    pub fields: BTreeMap<String, Option<toml::Value>>,
}

/// A whole update as a caller sends it: the Markdown body and the metadata
/// patch together.
///
/// One type for both, because a save is one request. `update_document` takes
/// them as separate arguments — the body is a file and the patch is a sidecar —
/// but no caller should have to know that, and both surfaces deserialize this.
#[derive(Debug, Clone, Default, serde::Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DocumentEdit {
    /// Replacement Markdown body. Omit to leave the body untouched.
    #[serde(default)]
    pub body: Option<String>,
    #[serde(flatten)]
    pub patch: DocumentPatch,
}
