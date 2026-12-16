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
    /// Absent leaves the status alone, `null` removes it, a value sets it.
    ///
    /// Three states, so the outer `Option` is the patch and the inner one is
    /// the value — the same JSON Merge Patch convention `fields` uses. With a
    /// single `Option`, `null` and "not mentioned" were the same thing, so the
    /// form's blank option reported a successful save and changed nothing.
    #[serde(default, deserialize_with = "present_or_absent")]
    pub status: Option<Option<String>>,
    /// Absent leaves it alone, `null` removes it, a value sets it. See
    /// [`status`](Self::status).
    #[serde(default, deserialize_with = "present_or_absent")]
    pub occurred_at: Option<Option<String>>,
    #[serde(default)]
    pub aliases: Option<Vec<String>>,
    #[serde(default)]
    pub labels: Option<Vec<String>>,
    #[serde(default)]
    pub actor: Option<String>,
    /// Custom sidecar keys to set or remove.
    ///
    /// `Some(value)` sets the key, `None` removes it — the JSON Merge Patch
    /// convention, where a null means "delete this". An empty map changes
    /// nothing, so the type's own default is "leave the extras alone".
    ///
    /// Without this, a field could be set when a document was created and never
    /// changed again through any surface: `create_document` took `extra` and
    /// nothing could touch it afterwards. Every consumer that models anything
    /// in a custom key — which is what `[nodes.*]` schemas exist to describe —
    /// had a write-once vault.
    ///
    /// Keys kataan defines itself are rejected, as they are on create: they
    /// have their own patch fields, and writing them here would emit the key
    /// twice.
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

/// Deserialize a field that may be absent, `null`, or a value.
///
/// `Option<Option<T>>` alone is not enough: serde collapses a `null` into the
/// outer `None`, which is exactly the ambiguity being removed. Called only when
/// the key is present, so reaching it at all means "the caller mentioned this".
fn present_or_absent<'de, T, D>(deserializer: D) -> std::result::Result<Option<T>, D::Error>
where
    T: serde::Deserialize<'de>,
    D: serde::Deserializer<'de>,
{
    T::deserialize(deserializer).map(Some)
}
