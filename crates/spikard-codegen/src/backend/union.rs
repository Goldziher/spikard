//! How the discriminator of a union selects a variant.

use serde_json::Value;

use crate::ir::{Api, Discriminator, EnumBase, Schema, Shape, Type};

/// The values of the discriminator that select one variant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Tags {
    pub(super) values: Vec<String>,
    /// Whether the variant on its own accepts no other value.
    pub(super) declared: bool,
}

/// The tags of each of `variants`, in their order, or why `discriminator` cannot select between them.
pub(super) fn tags(api: &Api, variants: &[Schema], discriminator: &Discriminator) -> Result<Vec<Tags>, String> {
    let mut found: Vec<Tags> = Vec::with_capacity(variants.len());
    for (index, variant) in variants.iter().enumerate() {
        let tags = of_variant(api, variant, discriminator)
            .map_err(|reason| format!("{} {reason}", variant_label(variant, index)))?;
        if let Some(value) = tags
            .values
            .iter()
            .find(|value| found.iter().any(|other| other.values.contains(value)))
        {
            return Err(format!("the value `{value}` selects several variants"));
        }
        found.push(tags);
    }
    Ok(found)
}

fn variant_label(variant: &Schema, index: usize) -> String {
    variant
        .type_name()
        .map_or_else(|| format!("variant {}", index + 1), |name| format!("`{name}`"))
}

fn of_variant(api: &Api, variant: &Schema, discriminator: &Discriminator) -> Result<Tags, &'static str> {
    let Some(Shape::Struct { fields, .. }) = shape_of(api, &variant.ty) else {
        return Err("is not an object with properties");
    };
    if variant.facets.nullable || is_nullable(api, &variant.ty) {
        return Err("accepts null");
    }
    let field = fields
        .iter()
        .find(|field| field.name == discriminator.property && field.required)
        .ok_or("does not require the property")?;
    let mapped: Vec<String> = discriminator
        .mapping
        .iter()
        .filter(|entry| variant.type_name() == Some(entry.type_name.as_str()))
        .map(|entry| entry.value.clone())
        .collect();
    let nullable = field.schema.facets.nullable || is_nullable(api, &field.schema.ty);
    let Some(allowed) = allowed_values(api, &field.schema.ty)? else {
        return if mapped.is_empty() {
            Err("has no value of its own")
        } else {
            Ok(Tags {
                values: mapped,
                declared: false,
            })
        };
    };
    // A variant accepts only its own values, whatever the mapping says. Without a mapping in the
    // document the only mapped value is the name of the component, which few documents mean.
    let common: Vec<String> = allowed.iter().filter(|value| mapped.contains(value)).cloned().collect();
    let values = if common.is_empty() { allowed.clone() } else { common };
    Ok(Tags {
        declared: !nullable && values.len() == allowed.len(),
        values,
    })
}

/// The strings that a property accepts. `None` if it accepts any.
fn allowed_values(api: &Api, ty: &Type) -> Result<Option<Vec<String>>, &'static str> {
    const NOT_TEXT: &str = "has a property that is not a string";
    let owned = |values: &[Value]| {
        values
            .iter()
            .map(|value| value.as_str().map(str::to_owned))
            .collect::<Option<Vec<_>>>()
            .map(Some)
            .ok_or(NOT_TEXT)
    };
    match resolve(api, ty) {
        Some(Resolved::Type(Type::String { .. })) => Ok(None),
        Some(Resolved::Type(Type::Literal { value })) => owned(std::slice::from_ref(value)),
        Some(Resolved::Shape(Shape::Enum {
            base: EnumBase::String,
            values,
        })) => owned(values),
        _ => Err(NOT_TEXT),
    }
}

/// What a type stands for after its aliases.
enum Resolved<'a> {
    Type(&'a Type),
    Shape(&'a Shape),
}

fn resolve<'a>(api: &'a Api, ty: &'a Type) -> Option<Resolved<'a>> {
    let Some(name) = names(api, ty).last() else {
        return Some(Resolved::Type(ty));
    };
    match &api.types.get(name)?.shape {
        Shape::Alias { target } => Some(Resolved::Type(target)),
        shape => Some(Resolved::Shape(shape)),
    }
}

/// The name of a type, then the name of each type it is an alias of.
pub(super) fn names<'a>(api: &'a Api, ty: &'a Type) -> impl Iterator<Item = &'a str> {
    let named = |ty: &'a Type| match ty {
        Type::Named { name } => Some(name.as_str()),
        _ => None,
    };
    std::iter::successors(named(ty), move |name| match &api.types.get(*name)?.shape {
        Shape::Alias { target } => named(target),
        _ => None,
    })
    // An alias never leads back to itself, but the types are not trusted to be finite here.
    .take(api.types.len() + 1)
}

/// The shape behind a named type and its aliases. `None` for a type without a shape.
pub(super) fn shape_of<'a>(api: &'a Api, ty: &'a Type) -> Option<&'a Shape> {
    match resolve(api, ty)? {
        Resolved::Shape(shape) => Some(shape),
        Resolved::Type(_) => None,
    }
}

/// Whether a component or one it is an alias of is nullable, which applies at every reference.
pub(super) fn is_nullable(api: &Api, ty: &Type) -> bool {
    names(api, ty).any(|name| api.types.get(name).is_some_and(|definition| definition.facets.nullable))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Tags, tags};
    use crate::frontend::openapi;
    use crate::ir::Shape;

    /// The tags of a union of `A` and `B`, which have these schemas for the property `kind`.
    fn union(a: &Value, b: &Value, mapping: &Value) -> Result<Vec<Tags>, String> {
        let variant = |kind: &Value| json!({ "type": "object", "required": ["kind"], "properties": { "kind": kind } });
        let document = json!({
            "openapi": "3.1.0",
            "info": { "title": "Tags", "version": "1" },
            "paths": {},
            "components": { "schemas": {
                "A": variant(a),
                "B": variant(b),
                "Union": {
                    "oneOf": [{ "$ref": "#/components/schemas/A" }, { "$ref": "#/components/schemas/B" }],
                    "discriminator": { "propertyName": "kind", "mapping": mapping }
                }
            } }
        });
        let api = openapi::parse(&document.to_string()).expect("a valid document").api;
        match &api.types["Union"].shape {
            Shape::Union {
                variants,
                discriminator: Some(discriminator),
                ..
            } => tags(&api, variants, discriminator),
            shape => Err(format!("not a union with a discriminator: {shape:?}")),
        }
    }

    fn expected(values: &[&str], declared: bool) -> Tags {
        Tags {
            values: values.iter().map(|value| (*value).to_owned()).collect(),
            declared,
        }
    }

    #[test]
    fn a_mapping_names_the_tags_of_a_free_string() {
        let text = json!({ "type": "string" });
        assert_eq!(
            union(
                &text,
                &text,
                &json!({ "a": "A", "one": "#/components/schemas/A", "b": "B" })
            ),
            Ok(vec![expected(&["a", "one"], false), expected(&["b"], false)])
        );
        assert_eq!(
            union(&text, &text, &json!({})),
            Ok(vec![expected(&["A"], false), expected(&["B"], false)]),
            "without a mapping, the names of the components are the tags"
        );
    }

    #[test]
    fn the_values_of_a_variant_win_over_the_name_of_the_component() {
        assert_eq!(
            union(&json!({ "const": "a" }), &json!({ "enum": ["b", "c"] }), &json!({})),
            Ok(vec![expected(&["a"], true), expected(&["b", "c"], true)])
        );
        assert_eq!(
            union(
                &json!({ "enum": ["a", "x"] }),
                &json!({ "const": "b" }),
                &json!({ "a": "A", "b": "B" })
            ),
            Ok(vec![expected(&["a"], false), expected(&["b"], true)])
        );
    }

    #[test]
    fn a_discriminator_that_selects_nothing_has_a_reason() {
        for (a, b, reason) in [
            (
                json!({ "const": "a" }),
                json!({ "const": "a" }),
                "the value `a` selects several variants",
            ),
            (
                json!({ "const": "a" }),
                json!({ "type": "integer" }),
                "`B` has a property that is not a string",
            ),
        ] {
            assert_eq!(union(&a, &b, &json!({})), Err(reason.to_owned()));
        }
    }
}
