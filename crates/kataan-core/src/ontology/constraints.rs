//! Field presence within a record and ownership across canonical records.
use super::*;
use crate::document::DocumentMetadata;

pub(super) fn present(table: &toml::Table, path: &str) -> bool {
    let mut keys = path.split('.');
    let Some(value) = table.get(keys.next().unwrap()) else {
        return false;
    };
    keys.try_fold(value, |value, key| value.as_table()?.get(key))
        .is_some()
}

impl NodeSchema {
    fn declares_path(&self, path: &str) -> bool {
        let mut keys = path.split('.');
        let mut field = self.fields.get(keys.next().unwrap());
        while let Some(key) = keys.next() {
            match field {
                Some(f) if f.r#type == FieldType::Interval => {
                    return matches!(key, "from" | "to") && keys.next().is_none()
                }
                Some(f) if f.r#type == FieldType::Table => field = f.fields.get(key),
                _ => return false,
            }
        }
        field.is_some()
    }

    pub(crate) fn constraint_errors(&self, kind: &str) -> Vec<Diagnostic> {
        let mut issues = Vec::new();
        let mut pending: Vec<_> = self
            .fields
            .iter()
            .map(|(key, f)| (key.clone(), f, true))
            .collect();
        while let Some((name, f, top)) = pending.pop() {
            let mut reject = |reason: &str| {
                issues.push(
                    Diagnostic::error(
                        codes::INVALID_ONTOLOGY_ENTRY,
                        format!("nodes.{kind}.fields.{name}: {reason}"),
                    )
                    .with_path(ONTOLOGY_FILE),
                )
            };
            if let Some(path) = &f.required_unless {
                if !top
                    || path.split('.').any(|k| k.trim().is_empty())
                    || path.split('.').next() == Some(name.as_str())
                    || !self.declares_path(path)
                {
                    reject(&format!(
                        "required_unless must name a declared path in another field, got `{path}`"
                    ));
                }
            }
            if f.unique == Some(true) {
                let item = if f.r#type == FieldType::Array {
                    f.items
                } else {
                    Some(f.r#type)
                };
                if !top
                    || !matches!(
                        item,
                        Some(
                            FieldType::String
                                | FieldType::Date
                                | FieldType::Instant
                                | FieldType::Reference
                                | FieldType::Integer
                                | FieldType::Boolean
                        )
                    )
                {
                    reject("unique needs a top-level string, date, instant, reference, integer, boolean or array of those");
                }
            }
            pending.extend(
                f.fields
                    .iter()
                    .map(|(key, child)| (format!("{name}.{key}"), child, false)),
            );
        }
        issues
    }

    pub(crate) fn has_unique(&self) -> bool {
        self.fields.values().any(|field| field.unique == Some(true))
    }
}

/// First owner per exact type, field and typed scalar. Repeating an alias on
/// the same document never makes resolution ambiguous.
#[derive(Default)]
pub(crate) struct UniqueValues(BTreeMap<(String, String, String), String>);

impl UniqueValues {
    pub(crate) fn record(
        &mut self,
        schema: &NodeSchema,
        id: &str,
        metadata: &DocumentMetadata,
    ) -> Vec<Diagnostic> {
        if !schema.has_unique() {
            return Vec::new();
        }
        let mut errors = Vec::new();
        let kind = &metadata.r#type;
        let table = match toml::Table::try_from(metadata) {
            Ok(table) => table,
            Err(err) => {
                return vec![Diagnostic::error(
                    codes::INVALID_VAULT_STRUCTURE,
                    format!("cannot check unique values of {id}: {err}"),
                )]
            }
        };
        for (name, field) in &schema.fields {
            if field.unique != Some(true) {
                continue;
            }
            let Some(value) = table.get(name) else {
                continue;
            };
            let items = match value {
                toml::Value::Array(items) => items.as_slice(),
                _ => std::slice::from_ref(value),
            };
            for item in items {
                let key = (kind.clone(), name.clone(), item.to_string());
                let first = self.0.entry(key).or_insert_with(|| id.to_owned());
                if first != id {
                    errors.push(Diagnostic::error(
                        codes::DUPLICATE_UNIQUE_FIELD,
                        format!("unique `{kind}.{name}` is shared by `{first}` and `{id}`"),
                    ));
                    // Keep the remaining values visible to later documents.
                }
            }
        }
        errors
    }
}
