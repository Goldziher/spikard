//! The order types are declared in, and the cycles between them.

use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;

use crate::ir::{AdditionalProperties, Shape, Type, TypeDef};

/// The names every type refers to, transitively, by name.
type Reachable<'a> = HashMap<&'a str, HashSet<&'a str>>;

/// The types of an [`Api`](crate::ir::Api) with their dependencies first.
///
/// A cycle has no such order. It is broken where it enters a struct, because every language can
/// declare a struct before it is complete. A cycle without a struct is broken anywhere.
pub(super) struct Order<'a> {
    types: Vec<&'a TypeDef>,
    position: HashMap<&'a str, usize>,
    reachable: Reachable<'a>,
    held: Reachable<'a>,
}

impl<'a> Order<'a> {
    pub(super) fn new(definitions: &'a IndexMap<String, TypeDef>) -> Self {
        let mut order = Self {
            types: Vec::with_capacity(definitions.len()),
            position: HashMap::new(),
            reachable: reachable(definitions, References::All),
            held: reachable(definitions, References::Held),
        };
        let mut visited = HashSet::new();
        for definition in definitions.values() {
            order.visit(definition, definitions, &mut visited);
        }
        order
    }

    fn visit(
        &mut self,
        definition: &'a TypeDef,
        definitions: &'a IndexMap<String, TypeDef>,
        visited: &mut HashSet<&'a str>,
    ) {
        if !visited.insert(&definition.name) {
            return;
        }
        for target in references(definition, References::All)
            .into_iter()
            .filter_map(|name| definitions.get(name))
        {
            let breaks_cycle =
                matches!(target.shape, Shape::Struct { .. }) && self.reaches(&target.name, &definition.name);
            if !breaks_cycle {
                self.visit(target, definitions, visited);
            }
        }
        self.position.insert(&definition.name, self.types.len());
        self.types.push(definition);
    }

    pub(super) fn types(&self) -> Vec<&'a TypeDef> {
        self.types.clone()
    }

    /// Whether the type refers to itself, directly or through others.
    pub(super) fn is_recursive(&self, name: &str) -> bool {
        self.reaches(name, name)
    }

    /// Whether `target` is not yet declared where `owner` is.
    pub(super) fn is_ahead(&self, owner: &str, target: &str) -> bool {
        self.position.get(target) >= self.position.get(owner)
    }

    /// Whether a value of `owner` that holds a `target` in place, not in a collection, would contain
    /// another `owner` in place, and so on without end.
    pub(super) fn is_infinite(&self, owner: &str, target: &str) -> bool {
        self.held.get(target).is_some_and(|names| names.contains(owner))
    }

    fn reaches(&self, from: &str, to: &str) -> bool {
        self.reachable.get(from).is_some_and(|names| names.contains(to))
    }
}

/// Which references of a type count.
#[derive(Clone, Copy, PartialEq, Eq)]
enum References {
    All,
    /// Those outside arrays and maps, which store their items elsewhere.
    Held,
}

fn reachable(definitions: &IndexMap<String, TypeDef>, kind: References) -> Reachable<'_> {
    definitions
        .values()
        .map(|definition| {
            let mut found = HashSet::new();
            let mut pending = references(definition, kind);
            while let Some(name) = pending.pop() {
                if found.insert(name)
                    && let Some(target) = definitions.get(name)
                {
                    pending.extend(references(target, kind));
                }
            }
            (definition.name.as_str(), found)
        })
        .collect()
}

/// The names `definition` refers to itself, in document order.
fn references(definition: &TypeDef, kind: References) -> Vec<&str> {
    let mut names = Vec::new();
    match &definition.shape {
        Shape::Struct {
            fields,
            additional_properties,
            ..
        } => {
            for field in fields {
                collect(&field.schema.ty, kind, &mut names);
            }
            if kind == References::All
                && let AdditionalProperties::Typed { values } = additional_properties
            {
                collect(&values.ty, kind, &mut names);
            }
        }
        Shape::Enum { .. } => {}
        Shape::Union { variants, .. } => {
            for variant in variants {
                collect(&variant.ty, kind, &mut names);
            }
        }
        Shape::Alias { target } => collect(target, kind, &mut names),
    }
    names
}

fn collect<'a>(ty: &'a Type, kind: References, names: &mut Vec<&'a str>) {
    match ty {
        Type::Named { name } => names.push(name),
        Type::Array { items: schema } | Type::Map { values: schema } if kind == References::All => {
            collect(&schema.ty, kind, names);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::Order;
    use crate::frontend::openapi;
    use crate::ir::Api;

    fn api(schemas: &serde_json::Value) -> Api {
        let document = serde_json::json!({
            "openapi": "3.1.0",
            "info": { "title": "Order", "version": "1" },
            "paths": {},
            "components": { "schemas": schemas }
        });
        openapi::parse(&document.to_string()).expect("a valid document").api
    }

    fn names(order: &Order<'_>) -> Vec<String> {
        order.types().iter().map(|definition| definition.name.clone()).collect()
    }

    #[test]
    fn dependencies_come_first() {
        let api = api(&serde_json::json!({
            "A": { "type": "object", "properties": { "b": { "$ref": "#/components/schemas/B" } } },
            "B": { "type": "array", "items": { "$ref": "#/components/schemas/C" } },
            "C": { "type": "string", "enum": ["x"] }
        }));
        let order = Order::new(&api.types);
        assert_eq!(names(&order), ["C", "B", "A"]);
        assert!(!order.is_recursive("A"));
        assert!(!order.is_ahead("A", "B"));
        assert!(!order.is_infinite("A", "B"));
    }

    #[test]
    fn a_cycle_is_broken_at_a_struct() {
        let api = api(&serde_json::json!({
            "Expression": { "oneOf": [
                { "$ref": "#/components/schemas/Number" },
                { "$ref": "#/components/schemas/Negation" }
            ] },
            "Number": { "type": "object", "properties": { "value": { "type": "number" } } },
            "Negation": {
                "type": "object",
                "properties": { "operand": { "$ref": "#/components/schemas/Expression" } }
            }
        }));
        let order = Order::new(&api.types);
        assert_eq!(names(&order), ["Number", "Expression", "Negation"]);
        assert!(order.is_recursive("Expression"));
        assert!(!order.is_recursive("Number"));
        assert!(order.is_ahead("Expression", "Negation"));
        assert!(!order.is_ahead("Negation", "Expression"));
        assert!(order.is_infinite("Negation", "Expression"));
    }

    #[test]
    fn a_collection_ends_an_infinite_value() {
        let api = api(&serde_json::json!({
            "Tree": {
                "type": "object",
                "properties": {
                    "children": { "type": "array", "items": { "$ref": "#/components/schemas/Tree" } }
                }
            }
        }));
        let order = Order::new(&api.types);
        assert!(order.is_recursive("Tree"));
        assert!(order.is_ahead("Tree", "Tree"));
        assert!(!order.is_infinite("Tree", "Tree"));
    }
}
