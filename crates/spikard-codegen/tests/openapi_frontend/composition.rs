//! `allOf`, and the constraints of schemas that apply together.

use serde_json::json;
use spikard_codegen::frontend::DiagnosticKind;
use spikard_codegen::ir::{AdditionalProperties, Facets, Schema, Shape, Type};

use super::{field, fields, found, named, nullable, parse_schemas, parsed_cleanly};

#[test]
fn all_of_merges_fields_and_reports_contradictions() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Base": {"type": "object", "properties": {
                "id": {"type": "string"}, "kind": {"type": "string"}, "size": {"type": "integer"}
            }},
            "Child": {"allOf": [
                {"$ref": "#/components/schemas/Base"},
                {"required": ["id"]},
                {"type": "object", "properties": {"kind": {"const": "child"}, "size": {"type": "string"}}}
            ]},
            "Wrapped": {"allOf": [{"$ref": "#/components/schemas/Base"}], "description": "Same type"}
        }),
    );
    let names: Vec<_> = fields(&parsed, "Child")
        .iter()
        .map(|field| field.name.as_str())
        .collect();
    assert_eq!(names, ["id", "kind", "size"]);
    assert!(field(&parsed, "Child", "id").required);
    assert_eq!(
        field(&parsed, "Child", "kind").schema.ty,
        Type::Literal { value: json!("child") }
    );
    assert_eq!(
        parsed.api.types["Wrapped"].shape,
        Shape::Alias { target: named("Base") }
    );
    // Only `size` contradicts: a constant narrows the string `kind`.
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Conflict, "/components/schemas/Child/allOf/2")]
    );
}

#[test]
fn the_stricter_of_two_bounds_applies() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Members": {"type": "string", "minLength": 1, "allOf": [{"maxLength": 10, "minLength": 2}, {"maxLength": 5}]},
            "Variant": {"maxLength": 10, "oneOf": [{"type": "string", "maxLength": 5}, {"type": "null"}]},
            "Base": {"type": "object", "properties": {"code": {"type": "string", "maxLength": 5}}},
            "Child": {"allOf": [
                {"$ref": "#/components/schemas/Base"},
                {"type": "object", "properties": {"code": {"type": "string", "maxLength": 10, "minLength": 1}}}
            ]}
        }),
    );
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
    let bounds = |facets: &Facets| (facets.constraints.min_length, facets.constraints.max_length);
    assert_eq!(bounds(&parsed.api.types["Members"].facets), (Some(2), Some(5)));
    assert_eq!(bounds(&parsed.api.types["Variant"].facets), (None, Some(5)));
    assert_eq!(
        bounds(&field(&parsed, "Child", "code").schema.facets),
        (Some(1), Some(5))
    );
}

#[test]
fn constraints_that_no_single_value_expresses_are_reported() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Members": {"type": "string", "allOf": [{"pattern": "^a"}, {"pattern": "b$"}]},
            "Variant": {"multipleOf": 0.5, "oneOf": [{"type": "number", "multipleOf": 0.2}, {"type": "null"}]},
            "Base": {"type": "object", "properties": {"code": {"type": "string", "pattern": "^a"}}},
            "Child": {"allOf": [
                {"$ref": "#/components/schemas/Base"},
                {"type": "object", "properties": {"code": {"type": "string", "pattern": "b$"}}}
            ]}
        }),
    );
    let conflict = |pointer| (DiagnosticKind::Conflict, pointer);
    let mut diagnostics = found(&parsed);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    assert_eq!(
        diagnostics,
        [
            conflict("/components/schemas/Child/allOf/1"),
            conflict("/components/schemas/Members/allOf/1"),
            conflict("/components/schemas/Variant/oneOf/0"),
        ]
    );
    let constraints = &parsed.api.types["Members"].facets.constraints;
    assert_eq!(constraints.pattern.as_deref(), Some("^a"));
}

#[test]
fn all_of_without_an_object_is_not_a_struct() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Slug": {"type": "string", "maxLength": 20},
            "Color": {"type": "string", "enum": ["red", "blue"]},
            "Inline": {"allOf": [{"type": "string", "maxLength": 10}, {"type": "string", "pattern": "^a"}]},
            "Refined": {"allOf": [{"$ref": "#/components/schemas/Slug"}, {"type": "string", "pattern": "^a"}]},
            "Formatted": {"allOf": [{"$ref": "#/components/schemas/Slug"}, {"type": "string", "format": "uuid"}]},
            "Chosen": {"allOf": [{"type": "string"}, {"$ref": "#/components/schemas/Color"}]},
            "Nested": {"allOf": [{"$ref": "#/components/schemas/Refined"}, {"type": "string", "minLength": 1}]},
            "Holder": {"type": "object", "properties": {
                "slug": {"allOf": [{"$ref": "#/components/schemas/Slug"}, {"type": "string", "minLength": 3}]}
            }}
        }),
    );
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
    let text = |format: Option<&str>| Type::String {
        format: format.map(str::to_owned),
    };
    for (name, target) in [
        ("Inline", text(None)),
        ("Refined", named("Slug")),
        ("Formatted", text(Some("uuid"))),
        ("Chosen", named("Color")),
        ("Nested", named("Refined")),
    ] {
        assert_eq!(parsed.api.types[name].shape, Shape::Alias { target }, "{name}");
    }
    let constraints = |name: &str| &parsed.api.types[name].facets.constraints;
    assert_eq!(constraints("Inline").max_length, Some(10));
    assert_eq!(constraints("Inline").pattern.as_deref(), Some("^a"));
    assert_eq!(constraints("Refined").pattern.as_deref(), Some("^a"));
    // `Formatted` no longer refers to `Slug`, so it takes over its bound.
    assert_eq!(constraints("Formatted").max_length, Some(20));

    let slug = &field(&parsed, "Holder", "slug").schema;
    assert_eq!(slug.facets.constraints.min_length, Some(3));
    let holder_slug = slug.type_name().expect("a named type");
    assert_eq!(
        parsed.api.types[holder_slug].shape,
        Shape::Alias { target: named("Slug") }
    );
}

#[test]
fn all_of_members_without_a_common_type_become_any_value() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Slug": {"type": "string"},
            "Inline": {"allOf": [{"type": "string"}, {"type": "integer"}]},
            "Referred": {"allOf": [{"$ref": "#/components/schemas/Slug"}, {"type": "integer"}]},
            "Object": {"allOf": [{"type": "object", "properties": {"a": {"type": "string"}}}, {"type": "string"}]}
        }),
    );
    for name in ["Inline", "Referred"] {
        assert_eq!(
            parsed.api.types[name].shape,
            Shape::Alias { target: Type::Any },
            "{name}"
        );
    }
    assert_eq!(fields(&parsed, "Object").len(), 1);
    let unsupported = |pointer| (DiagnosticKind::Unsupported, pointer);
    let mut diagnostics = found(&parsed);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    assert_eq!(
        diagnostics,
        [
            unsupported("/components/schemas/Inline/allOf/1"),
            unsupported("/components/schemas/Object/allOf/1"),
            unsupported("/components/schemas/Referred/allOf/1"),
        ]
    );
}

#[test]
fn a_redeclared_property_keeps_what_either_schema_knows() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Base": {
                "type": "object",
                "required": ["open"],
                "properties": {
                    "id": {"type": "string", "maxLength": 5},
                    "kind": {"const": "base"},
                    "note": {"type": ["string", "null"]}
                }
            },
            "Child": {"allOf": [
                {"$ref": "#/components/schemas/Base"},
                {"type": "object", "properties": {
                    "id": {"description": "Identifies the child"},
                    "kind": {"type": "string"},
                    "note": {"type": "string"},
                    "open": {"type": ["string", "null"]}
                }}
            ]}
        }),
    );
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
    let text = Type::String { format: None };

    let id = &field(&parsed, "Child", "id").schema;
    assert_eq!(id.ty, text);
    assert!(!id.facets.nullable);
    assert_eq!(id.facets.constraints.max_length, Some(5));
    assert_eq!(id.facets.docs.description.as_deref(), Some("Identifies the child"));

    assert_eq!(
        field(&parsed, "Child", "kind").schema.ty,
        Type::Literal { value: json!("base") }
    );
    assert_eq!(field(&parsed, "Child", "note").schema, Schema::new(text.clone()));

    let open = field(&parsed, "Child", "open");
    assert!(open.required);
    assert_eq!(open.schema, nullable(text));
}

#[test]
fn all_of_is_nullable_only_when_every_member_is() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Both": {"allOf": [{"type": ["string", "null"]}, {"type": ["string", "null"], "minLength": 1}]},
            "One": {"allOf": [{"type": ["string", "null"]}, {"type": "string"}]},
            "Maybe": {"type": ["string", "null"], "maxLength": 9},
            "Never": {"allOf": [{"$ref": "#/components/schemas/Maybe"}, {"type": "string"}]},
            "Color": {"enum": ["red", null]},
            "Widened": {"allOf": [{"$ref": "#/components/schemas/Color"}, {"type": "string"}]}
        }),
    );
    let facets = |name: &str| &parsed.api.types[name].facets;
    assert!(facets("Both").nullable);
    assert!(!facets("One").nullable);
    // `Maybe` itself accepts null, so `Never` cannot refer to it.
    assert_eq!(
        parsed.api.types["Never"].shape,
        Shape::Alias {
            target: Type::String { format: None }
        }
    );
    assert!(!facets("Never").nullable);
    assert_eq!(facets("Never").constraints.max_length, Some(9));
    // Only the reference knows the values, and it brings null along.
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Conflict, "/components/schemas/Widened/allOf/1")]
    );
}

#[test]
fn all_of_takes_over_what_a_parent_says_about_the_whole_object() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Root": {"type": "object", "minProperties": 2, "properties": {"id": {"type": "string"}}},
            "Middle": {"allOf": [
                {"$ref": "#/components/schemas/Root"},
                {"type": "object", "maxProperties": 9, "properties": {"a": {"type": "string"}}}
            ]},
            "Leaf": {"allOf": [
                {"$ref": "#/components/schemas/Middle"},
                {"type": "object", "minProperties": 3, "properties": {"b": {"type": "string"}}}
            ]}
        }),
    );
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
    let bounds = |name: &str| {
        let constraints = &parsed.api.types[name].facets.constraints;
        (constraints.min_properties, constraints.max_properties)
    };
    assert_eq!(bounds("Root"), (Some(2), None));
    assert_eq!(bounds("Middle"), (Some(2), Some(9)));
    assert_eq!(bounds("Leaf"), (Some(3), Some(9)));
}

#[test]
fn the_values_of_undeclared_properties_satisfy_every_member() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Texts": {
                "type": "object",
                "properties": {"id": {"type": "string"}},
                "additionalProperties": {"type": "string", "maxLength": 5}
            },
            "Narrowed": {"allOf": [
                {"$ref": "#/components/schemas/Texts"},
                {"type": "object", "additionalProperties": {"type": "string", "minLength": 1}}
            ]},
            "Contradicted": {"allOf": [
                {"$ref": "#/components/schemas/Texts"},
                {"type": "object", "additionalProperties": {"type": "integer"}}
            ]}
        }),
    );
    let Shape::Struct {
        additional_properties: AdditionalProperties::Typed { values },
        ..
    } = &parsed.api.types["Narrowed"].shape
    else {
        panic!("Narrowed does not type its undeclared properties");
    };
    assert_eq!(values.facets.constraints.min_length, Some(1));
    assert_eq!(values.facets.constraints.max_length, Some(5));
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Conflict, "/components/schemas/Contradicted/allOf/1")]
    );
}
