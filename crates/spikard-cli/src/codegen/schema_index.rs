use openapiv3::{OpenAPI, ReferenceOr, Schema};
use std::collections::BTreeMap;

/// Last segment of a JSON pointer reference: `User` for `#/components/schemas/User`.
#[must_use]
pub fn reference_name(reference: &str) -> &str {
    reference.rsplit_once('/').map_or(reference, |(_, name)| name)
}

/// Simple registry that lets generators resolve `$ref` identifiers to concrete schemas.
#[derive(Debug, Default, Clone)]
pub struct SchemaRegistry {
    schemas: BTreeMap<String, Schema>,
}

impl SchemaRegistry {
    /// Build a registry from the `OpenAPI` spec's component schemas.
    #[must_use]
    pub fn from_spec(spec: &OpenAPI) -> Self {
        let mut registry = Self::default();
        if let Some(components) = &spec.components {
            for (name, schema_ref) in &components.schemas {
                if let ReferenceOr::Item(schema) = schema_ref {
                    registry.schemas.insert(name.clone(), schema.clone());
                }
            }
        }
        registry
    }

    /// Lookup the schema identified by a JSON pointer reference (e.g. `#/components/schemas/User`).
    #[must_use]
    pub fn resolve_reference(&self, reference: &str) -> Option<&Schema> {
        reference.rsplit('/').next().and_then(|name| self.schemas.get(name))
    }

    /// Resolve either inline schemas or `$ref` entries to a `Schema`.
    #[must_use]
    pub fn resolve<'a>(&'a self, schema_ref: &'a ReferenceOr<Schema>) -> Option<&'a Schema> {
        match schema_ref {
            ReferenceOr::Item(schema) => Some(schema),
            ReferenceOr::Reference { reference } => self.resolve_reference(reference),
        }
    }
}
