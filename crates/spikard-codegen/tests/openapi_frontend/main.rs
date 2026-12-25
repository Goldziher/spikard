//! Rules of the `OpenAPI` front end that the snapshots do not isolate.

mod composition;

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use spikard_codegen::CodegenError;
use spikard_codegen::frontend::{DiagnosticKind, Parsed, Support, openapi};
use spikard_codegen::ir::{
    AdditionalProperties, Api, ApiKeyLocation, DiscriminatorMapping, EnumBase, Facets, Field, HttpMethod, MediaKind,
    ResponseCondition, Schema, SecuritySchemeKind, Shape, Type,
};

fn document(version: &str, schemas: &Value) -> Value {
    json!({
        "openapi": version,
        "info": {"title": "Test", "version": "1"},
        "paths": {},
        "components": {"schemas": schemas}
    })
}

fn parse(document: &Value) -> Parsed {
    openapi::parse(&document.to_string()).unwrap_or_else(|error| panic!("{error}"))
}

fn parse_schemas(version: &str, schemas: &Value) -> Parsed {
    parse(&document(version, schemas))
}

fn error(document: &Value) -> CodegenError {
    openapi::parse(&document.to_string()).expect_err("the document is invalid")
}

fn invalid_pointer(document: &Value) -> String {
    match error(document) {
        CodegenError::InvalidSpec { pointer, .. } => pointer,
        other => panic!("expected an invalid spec, got {other}"),
    }
}

fn found(parsed: &Parsed) -> Vec<(DiagnosticKind, &str)> {
    parsed
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.kind, diagnostic.pointer.as_str()))
        .collect()
}

/// The diagnostics as an error, so that a failure prints them.
fn parsed_cleanly(parsed: &Parsed) -> Result<(), Vec<String>> {
    if parsed.diagnostics.is_empty() {
        Ok(())
    } else {
        Err(parsed.diagnostics.iter().map(ToString::to_string).collect())
    }
}

fn fields<'a>(parsed: &'a Parsed, name: &str) -> &'a [Field] {
    match &parsed.api.types[name].shape {
        Shape::Struct { fields, .. } => fields,
        other => panic!("{name} is not a struct: {other:?}"),
    }
}

fn field<'a>(parsed: &'a Parsed, name: &str, field: &str) -> &'a Field {
    fields(parsed, name)
        .iter()
        .find(|candidate| candidate.name == field)
        .unwrap_or_else(|| panic!("{name} has no field {field}"))
}

fn named(name: &str) -> Type {
    Type::Named { name: name.to_owned() }
}

fn nullable(ty: Type) -> Schema {
    Schema {
        ty,
        facets: Facets {
            nullable: true,
            ..Facets::default()
        },
    }
}

#[test]
fn every_spelling_of_null_becomes_a_nullable_facet() {
    let text = Type::String { format: None };
    let old = parse_schemas(
        "3.0.3",
        &json!({"T": {"type": "object", "properties": {"a": {"type": "string", "nullable": true}}}}),
    );
    assert_eq!(field(&old, "T", "a").schema, nullable(text.clone()));
    assert_eq!(parsed_cleanly(&old), Ok(()));

    let new = parse_schemas(
        "3.1.0",
        &json!({"T": {"type": "object", "properties": {
            "a": {"type": ["string", "null"]},
            "b": {"oneOf": [{"type": "string"}, {"type": "null"}]},
            "c": {"anyOf": [{"$ref": "#/components/schemas/U"}, {"type": "null"}]}
        }}, "U": {"type": "object", "properties": {"x": {"type": "string"}}}}),
    );
    assert_eq!(field(&new, "T", "a").schema, nullable(text.clone()));
    assert_eq!(field(&new, "T", "b").schema, nullable(text));
    assert_eq!(field(&new, "T", "c").schema, nullable(named("U")));
    assert_eq!(parsed_cleanly(&new), Ok(()));
}

#[test]
fn keywords_of_the_other_version_are_applied_and_reported() {
    let old = parse_schemas("3.0.3", &json!({"T": {"type": ["string", "null"]}}));
    assert!(old.api.types["T"].facets.nullable);
    assert_eq!(
        found(&old),
        [(DiagnosticKind::VersionMismatch, "/components/schemas/T/type")]
    );

    let new = parse_schemas("3.1.0", &json!({"T": {"type": "string", "nullable": true}}));
    assert!(new.api.types["T"].facets.nullable);
    assert_eq!(
        found(&new),
        [(DiagnosticKind::VersionMismatch, "/components/schemas/T/nullable")]
    );
}

#[test]
fn both_forms_of_an_exclusive_bound_are_normalised() {
    let old = parse_schemas(
        "3.0.3",
        &json!({"T": {"type": "integer", "minimum": 1, "exclusiveMinimum": true}}),
    );
    let new = parse_schemas("3.1.0", &json!({"T": {"type": "integer", "exclusiveMinimum": 1}}));
    for parsed in [&old, &new] {
        let constraints = &parsed.api.types["T"].facets.constraints;
        assert_eq!(constraints.exclusive_minimum, Some(1.into()));
        assert_eq!(constraints.minimum, None);
        assert_eq!(parsed_cleanly(parsed), Ok(()));
    }
}

#[test]
fn unsupported_schema_keywords_are_reported_with_their_pointer() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({"T": {
            "type": "object",
            "properties": {"a/b": {"type": "string", "not": {"const": "x"}}},
            "patternProperties": {"^x": {"type": "string"}},
            "x-internal": true
        }, "Never": false}),
    );
    let mut diagnostics = found(&parsed);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    assert_eq!(
        diagnostics,
        [
            (DiagnosticKind::Unsupported, "/components/schemas/Never"),
            (DiagnosticKind::Unsupported, "/components/schemas/T/patternProperties"),
            (DiagnosticKind::Unsupported, "/components/schemas/T/properties/a~1b/not"),
        ]
    );
}

#[test]
fn unsupported_document_constructs_are_reported_with_their_pointer() {
    let parsed = parse(&json!({
        "openapi": "3.1.0",
        "info": {"title": "Test", "version": "1"},
        "webhooks": {},
        "paths": {
            "/a": {"get": {
                "callbacks": {},
                "responses": {"200": {"description": "ok", "links": {}, "content": {
                    "application/json": {"schema": {"$ref": "other.yaml#/T"}}
                }}}
            }},
            "/b": {"$ref": "paths.yaml#/b"}
        }
    }));
    let mut diagnostics = found(&parsed);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    assert_eq!(
        diagnostics,
        [
            (DiagnosticKind::Unsupported, "/paths/~1a/get/callbacks"),
            (
                DiagnosticKind::ExternalReference,
                "/paths/~1a/get/responses/200/content/application~1json/schema"
            ),
            (DiagnosticKind::Unsupported, "/paths/~1a/get/responses/200/links"),
            (DiagnosticKind::ExternalReference, "/paths/~1b"),
            (DiagnosticKind::Unsupported, "/webhooks"),
        ]
    );
}

#[test]
fn documents_of_other_versions_are_rejected() {
    for (spec, expected) in [
        (json!({"swagger": "2.0"}), "Swagger 2.0"),
        (json!({"openapi": "3.2.0"}), "OpenAPI 3.2.0"),
        (json!({"openapi": "3.10.0"}), "OpenAPI 3.10.0"),
    ] {
        match error(&spec) {
            CodegenError::UnsupportedSpecVersion(version) => assert_eq!(version, expected),
            other => panic!("expected an unsupported version, got {other}"),
        }
    }
}

#[test]
fn text_that_is_not_a_document_is_a_syntax_error() {
    assert!(matches!(
        openapi::parse("{\"openapi\": "),
        Err(CodegenError::SpecSyntax(_))
    ));
    assert!(matches!(
        openapi::parse("openapi: [3.1.0"),
        Err(CodegenError::SpecSyntax(_))
    ));

    let error = openapi::parse("{\n  \"openapi\": [}\n").expect_err("not JSON");
    let source = std::error::Error::source(&error).and_then(|source| source.downcast_ref::<serde_json::Error>());
    assert_eq!(
        source.map(serde_json::Error::line),
        Some(2),
        "the source has the position"
    );
}

#[test]
fn malformed_documents_are_rejected_at_the_offending_value() {
    let operation = json!({"operationId": "same", "responses": {}});
    let mut repeated_id = document("3.1.0", &json!({}));
    repeated_id["paths"] = json!({"/a": {"get": operation}, "/b": {"get": operation}});
    assert_eq!(invalid_pointer(&repeated_id), "/paths/~1b/get");

    let mut bad_status = document("3.1.0", &json!({}));
    bad_status["paths"] = json!({"/a": {"get": {"responses": {"6XX": {"description": "?"}}}}});
    assert_eq!(invalid_pointer(&bad_status), "/paths/~1a/get/responses/6XX");

    let unresolved = document("3.1.0", &json!({"T": {"$ref": "#/components/schemas/Missing"}}));
    assert_eq!(invalid_pointer(&unresolved), "/components/schemas/T");

    let wrong_type = document("3.1.0", &json!({"T": {"type": "string", "minLength": "1"}}));
    assert_eq!(invalid_pointer(&wrong_type), "/components/schemas/T/minLength");
}

#[test]
fn references_that_never_reach_a_shape_are_rejected() {
    let reference = |name: &str| json!({"$ref": format!("#/components/schemas/{name}")});
    let alias = document("3.1.0", &json!({"A": reference("B"), "B": reference("A")}));
    assert_eq!(invalid_pointer(&alias), "/components/schemas/A");

    let own = json!({"type": "object", "properties": {"x": {"type": "string"}}});
    let inheritance = document(
        "3.1.0",
        &json!({"A": {"allOf": [reference("B"), own]}, "B": {"allOf": [reference("A"), own]}}),
    );
    assert_eq!(invalid_pointer(&inheritance), "/components/schemas/A");

    let unnamed = document(
        "3.1.0",
        &json!({"A": {"type": "object", "properties": {
            "list": {"type": "array", "items": {"$ref": "#/components/schemas/A/properties/list"}}
        }}}),
    );
    assert_eq!(invalid_pointer(&unnamed), "/components/schemas/A/properties/list");
}

#[test]
fn recursive_schemas_refer_to_themselves_by_name() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({"Tree": {"type": "object", "properties": {
            "children": {"type": "array", "items": {"$ref": "#/components/schemas/Tree"}},
            "meta": {"type": "object", "properties": {
                "parent": {"$ref": "#/components/schemas/Tree/properties/meta"}
            }}
        }}}),
    );
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
    assert_eq!(
        field(&parsed, "Tree", "children").schema.ty,
        Type::Array {
            items: Box::new(Schema::new(named("Tree")))
        }
    );
    assert_eq!(field(&parsed, "TreeMeta", "parent").schema.ty, named("TreeMeta"));
}

#[test]
fn a_synthesised_name_never_takes_a_component_name() {
    let role = json!({"type": "string", "enum": ["admin"]});
    let parsed = parse_schemas(
        "3.1.0",
        &json!({"User": {"type": "object", "properties": {"role": role}}, "user_role": {"type": "integer"}}),
    );
    assert_eq!(field(&parsed, "User", "role").schema.ty, named("UserRole2"));
    assert_eq!(
        parsed.api.types["user_role"].shape,
        Shape::Alias {
            target: Type::Integer { format: None }
        }
    );
}

#[test]
fn enum_values_keep_their_type_and_lose_null() {
    let parsed = parse_schemas("3.1.0", &json!({"T": {"enum": [1, 2, null]}, "M": {"enum": [1, "a"]}}));
    assert!(parsed.api.types["T"].facets.nullable);
    assert_eq!(
        parsed.api.types["T"].shape,
        Shape::Enum {
            base: EnumBase::Integer,
            values: vec![json!(1), json!(2)]
        }
    );
    assert!(matches!(
        parsed.api.types["M"].shape,
        Shape::Enum {
            base: EnumBase::Mixed,
            ..
        }
    ));
}

#[test]
fn enum_values_that_contradict_the_declared_type_are_reported() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Text": {"type": "string", "enum": ["a", 1, null]},
            "Count": {"type": ["integer", "null"], "enum": [1, 2.0, null]}
        }),
    );
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Conflict, "/components/schemas/Text/enum/1")]
    );
}

#[test]
fn free_form_and_typed_maps_are_not_structs() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Free": {"type": "object"},
            "Typed": {"type": "object", "additionalProperties": {"type": "integer"}},
            "Empty": {"type": "object", "additionalProperties": false}
        }),
    );
    let map = |ty| Shape::Alias {
        target: Type::Map {
            values: Box::new(Schema::new(ty)),
        },
    };
    assert_eq!(parsed.api.types["Free"].shape, map(Type::Any));
    assert_eq!(parsed.api.types["Typed"].shape, map(Type::Integer { format: None }));
    assert_eq!(
        parsed.api.types["Empty"].shape,
        Shape::Struct {
            fields: Vec::new(),
            additional_properties: AdditionalProperties::Forbidden,
            parents: Vec::new()
        }
    );
}

#[test]
fn a_header_keeps_the_media_type_of_its_content() {
    let mut spec = document("3.1.0", &json!({}));
    let text = json!({"type": "string"});
    spec["paths"] = json!({"/a": {"get": {"responses": {"200": {"description": "ok", "headers": {
        "X-Json": {"content": {"application/json": {"schema": text}}},
        "X-Plain": {"schema": text}
    }}}}}});
    let parsed = parse(&spec);
    let headers: Vec<_> = parsed.api.operations[0].responses[0]
        .headers
        .iter()
        .map(|header| (header.name.as_str(), header.content_type.as_deref()))
        .collect();
    assert_eq!(headers, [("X-Json", Some("application/json")), ("X-Plain", None)]);
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
}

#[test]
fn a_discriminator_lists_every_tag_value() {
    let variant = json!({"type": "object", "required": ["kind"], "properties": {"kind": {"type": "string"}}});
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Pet": {
                "oneOf": [{"$ref": "#/components/schemas/Cat"}, {"$ref": "#/components/schemas/Dog"}],
                "discriminator": {"propertyName": "kind", "mapping": {
                    "kitty": "#/components/schemas/Cat",
                    "lost": "#/components/schemas/Fish"
                }}
            },
            "Cat": variant, "Dog": variant, "Fish": variant
        }),
    );
    let Shape::Union {
        discriminator: Some(discriminator),
        ..
    } = &parsed.api.types["Pet"].shape
    else {
        panic!("Pet is not a tagged union");
    };
    let entry = |value: &str, type_name: &str| DiscriminatorMapping {
        value: value.to_owned(),
        type_name: type_name.to_owned(),
    };
    assert_eq!(discriminator.property, "kind");
    assert_eq!(discriminator.mapping, [entry("kitty", "Cat"), entry("Dog", "Dog")]);
    assert_eq!(
        found(&parsed),
        [(
            DiagnosticKind::Conflict,
            "/components/schemas/Pet/discriminator/mapping/lost"
        )]
    );
}

#[test]
fn a_discriminator_value_selects_one_variant_only() {
    let variant = json!({"type": "object", "required": ["kind"], "properties": {"kind": {"type": "string"}}});
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Pet": {
                "oneOf": [{"$ref": "#/components/schemas/Cat"}, {"$ref": "#/components/schemas/Dog"}],
                "discriminator": {"propertyName": "kind", "mapping": {"Cat": "#/components/schemas/Dog"}}
            },
            "Cat": variant, "Dog": variant
        }),
    );
    let Shape::Union {
        discriminator: Some(discriminator),
        ..
    } = &parsed.api.types["Pet"].shape
    else {
        panic!("Pet is not a tagged union");
    };
    assert_eq!(
        discriminator.mapping,
        [DiscriminatorMapping {
            value: "Cat".to_owned(),
            type_name: "Dog".to_owned()
        }]
    );
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Conflict, "/components/schemas/Pet/discriminator")]
    );
}

/// `generate sql` describes `inet` columns this way.
#[test]
fn union_variants_inherit_the_type_beside_them() {
    let parsed = parse_schemas(
        "3.1.0",
        &json!({"Address": {"type": "string", "oneOf": [{"format": "ipv4"}, {"format": "ipv6"}]}}),
    );
    let Shape::Union { variants, .. } = &parsed.api.types["Address"].shape else {
        panic!("Address is not a union");
    };
    let text = |format: &str| {
        Schema::new(Type::String {
            format: Some(format.to_owned()),
        })
    };
    assert_eq!(*variants, [text("ipv4"), text("ipv6")]);
    assert_eq!(parsed_cleanly(&parsed), Ok(()));
}

fn secured_document() -> Value {
    let responses = json!({"200": {"description": "ok"}});
    json!({
        "openapi": "3.1.0",
        "info": {"title": "Test", "version": "1"},
        "security": [{"Key": []}],
        "paths": {
            "/default": {"get": {"operationId": "default", "responses": responses}},
            "/public": {"get": {"operationId": "public", "security": [], "responses": responses}},
            "/scoped": {"get": {"operationId": "scoped", "security": [{"Token": ["read"]}, {}], "responses": responses}}
        },
        "components": {"securitySchemes": {
            "Key": {"type": "apiKey", "in": "header", "name": "X-Key"},
            "Token": {"type": "http", "scheme": "BEARER"}
        }}
    })
}

#[test]
fn operations_carry_their_effective_security() {
    let parsed = parse(&secured_document());
    let security: Vec<_> = parsed
        .api
        .operations
        .iter()
        .map(|operation| {
            let alternatives: Vec<Vec<_>> = operation
                .security
                .iter()
                .map(|requirement| {
                    requirement
                        .schemes
                        .iter()
                        .map(|scheme| (scheme.scheme.as_str(), scheme.scopes.join(" ")))
                        .collect()
                })
                .collect();
            (operation.id.as_str(), alternatives)
        })
        .collect();
    assert_eq!(
        security,
        [
            ("default", vec![vec![("Key", String::new())]]),
            ("public", vec![]),
            ("scoped", vec![vec![("Token", "read".to_owned())], vec![]]),
        ]
    );
    assert_eq!(
        parsed.api.security_schemes["Key"].kind,
        SecuritySchemeKind::ApiKey {
            location: ApiKeyLocation::Header,
            name: "X-Key".to_owned()
        }
    );
    assert_eq!(
        parsed.api.security_schemes["Token"].kind,
        SecuritySchemeKind::HttpBearer { format: None }
    );
}

#[test]
fn malformed_security_is_an_error_and_never_a_public_operation() {
    let mut undeclared = secured_document();
    undeclared["paths"]["/default"]["get"]["security"] = json!([{"Typo": []}]);
    assert_eq!(invalid_pointer(&undeclared), "/paths/~1default/get/security/0/Typo");

    let mut not_a_list = secured_document();
    not_a_list["security"] = json!({"Key": []});
    assert_eq!(invalid_pointer(&not_a_list), "/security");

    let mut external = secured_document();
    external["components"]["securitySchemes"]["Key"] = json!({"$ref": "auth.yaml#/Key"});
    assert_eq!(invalid_pointer(&external), "/security/0/Key");
}

#[test]
fn a_shared_component_defines_its_types_once() {
    let mut spec = document("3.1.0", &json!({}));
    let reference = json!({"$ref": "#/components/parameters/Sort"});
    spec["components"]["parameters"] = json!({"Sort": {
        "name": "sort", "in": "query", "schema": {"type": "string", "enum": ["asc", "desc"], "not": {}}
    }});
    spec["paths"] = json!({
        "/a": {"get": {"parameters": [reference], "responses": {}}},
        "/b": {"get": {"parameters": [reference], "responses": {}}}
    });
    let parsed = parse(&spec);
    let types: Vec<_> = parsed.api.types.keys().collect();
    assert_eq!(types, ["Sort"]);
    for operation in &parsed.api.operations {
        assert_eq!(operation.parameters[0].schema.ty, named("Sort"));
    }
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Unsupported, "/components/parameters/Sort/schema/not")]
    );
}

#[test]
fn a_derived_operation_id_yields_to_a_declared_one() {
    let mut spec = document("3.1.0", &json!({}));
    spec["paths"] = json!({
        "/users": {"get": {"responses": {}}},
        "/zzz": {"get": {"operationId": "getUsers", "responses": {}}}
    });
    let parsed = parse(&spec);
    let ids: Vec<_> = parsed
        .api
        .operations
        .iter()
        .map(|operation| (operation.id.as_str(), operation.declared_id))
        .collect();
    assert_eq!(ids, [("GetUsers2", false), ("getUsers", true)]);
}

#[test]
fn a_path_template_that_disagrees_with_its_parameters_is_reported() {
    let mut spec = document("3.1.0", &json!({}));
    spec["paths"] = json!({"/users/{id}": {"get": {"responses": {}, "parameters": [
        {"name": "userId", "in": "path", "required": true, "schema": {"type": "string"}}
    ]}}});
    let messages: Vec<_> = parse(&spec).diagnostics.iter().map(ToString::to_string).collect();
    assert_eq!(
        messages,
        [
            "#/paths/~1users~1{id}/get: the path placeholder `id` has no parameter",
            "#/paths/~1users~1{id}/get: the path parameter `userId` has no placeholder in the path",
        ]
    );
}

/// Read `constructs_<version>.yaml` and take out what the versions express differently: the version
/// itself and `PaymentKind`, a `const` that 3.0 can only write as an enum with one value.
fn constructs(version: &str) -> (Api, Shape, Vec<String>) {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data/openapi_schemas")
        .join(format!("constructs_{version}.yaml"));
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let Parsed { mut api, diagnostics } = openapi::parse(&text).unwrap_or_else(|error| panic!("{error}"));
    api.source.version.clear();
    let kind = api.types.shift_remove("PaymentKind").expect("the payment kind");
    let pointers = diagnostics.into_iter().map(|diagnostic| diagnostic.pointer).collect();
    (api, kind.shape, pointers)
}

#[test]
fn both_versions_describe_the_same_api_in_their_own_spelling() {
    let (old, old_kind, old_diagnostics) = constructs("3_0");
    let (new, new_kind, new_diagnostics) = constructs("3_1");
    assert_eq!(old, new);
    assert_eq!(new.types.len(), 5, "{:?}", new.types.keys());
    assert_eq!(
        old_kind,
        Shape::Enum {
            base: EnumBase::String,
            values: vec![json!("card")]
        }
    );
    assert_eq!(
        new_kind,
        Shape::Alias {
            target: Type::Literal { value: json!("card") }
        }
    );
    // Only 3.1 gives keywords beside a `$ref` a meaning.
    assert_eq!(
        old_diagnostics,
        [
            "/components/schemas/Payment/properties/payee",
            "/paths/~1payments~1{paymentId}/get/responses/404/description",
        ]
    );
    assert_eq!(new_diagnostics, Vec::<String>::new());
}

#[test]
fn constructs_of_openapi_3_1_are_reported_in_a_3_0_document() {
    let parsed = parse_schemas(
        "3.0.3",
        &json!({
            "A": {"oneOf": [{"type": "string"}, {"type": "null"}]},
            "B": {"const": "x"},
            "C": {"type": "string", "examples": ["x"]},
            "D": {"type": "null"},
            "E": {"type": "array", "items": true}
        }),
    );
    assert!(parsed.api.types["A"].facets.nullable);
    assert_eq!(parsed.api.types["D"].shape, Shape::Alias { target: Type::Null });
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::VersionMismatch, "/components/schemas/A/oneOf/1/type"),
            (DiagnosticKind::VersionMismatch, "/components/schemas/B/const"),
            (DiagnosticKind::VersionMismatch, "/components/schemas/C/examples"),
            (DiagnosticKind::VersionMismatch, "/components/schemas/D/type"),
            (DiagnosticKind::VersionMismatch, "/components/schemas/E/items"),
        ]
    );
}

#[test]
fn schema_keywords_that_lose_to_another_are_reported() {
    let tag = json!({"propertyName": "kind"});
    let parsed = parse_schemas(
        "3.1.0",
        &json!({
            "Constant": {"const": 1, "oneOf": [{"type": "integer"}, {"type": "string"}]},
            "Listed": {"enum": ["a"], "anyOf": [{"type": "string"}]},
            "Untyped": {"format": "date-time"},
            "Image": {"contentMediaType": "image/png"},
            "Base": {"type": "object", "properties": {"kind": {"type": "string"}}},
            "Child": {
                "allOf": [{"$ref": "#/components/schemas/Base"}],
                "discriminator": {"propertyName": "kind"}
            },
            "Member": {"allOf": [
                {"$ref": "#/components/schemas/Base"},
                {"type": "object", "properties": {"a": {"type": "string"}}, "discriminator": tag}
            ]},
            "Encoded": {"allOf": [{"type": "string"}], "contentEncoding": "base64"},
            "Media": {"oneOf": [{"type": "string"}, {"type": "integer"}], "contentMediaType": "image/png"},
            "Mixed": {"type": ["string", "integer"], "anyOf": [{"minLength": 1}, {"minimum": 1}]},
            "Tagged": {"const": 1, "discriminator": tag},
            "Values": {"enum": ["a"], "discriminator": tag},
            "Single": {"oneOf": [{"$ref": "#/components/schemas/Base"}, {"type": "null"}], "discriminator": tag},
            "Beside": {
                "type": "object",
                "properties": {"kind": {"type": "string"}},
                "oneOf": [{"required": ["a"]}, {"required": ["b"]}],
                "anyOf": [{"required": ["c"]}, {"required": ["d"]}],
                "discriminator": tag
            },
            "Flag": {"type": "boolean", "format": "int32"},
            "List": {"type": "array", "format": "csv", "items": {"type": "string"}},
            "Object": {"type": "object", "format": "date"},
            "Annotated": {"type": "string", "allOf": [{"format": "uuid"}]},
            "Shared": {"type": "string", "format": "uri", "oneOf": [{"format": "ipv4"}, {"format": "ipv6"}]}
        }),
    );
    let unsupported = |pointer| (DiagnosticKind::Unsupported, pointer);
    let mut diagnostics = found(&parsed);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    assert_eq!(
        diagnostics,
        [
            unsupported("/components/schemas/Annotated/allOf/0/format"),
            unsupported("/components/schemas/Beside/anyOf"),
            unsupported("/components/schemas/Beside/discriminator"),
            unsupported("/components/schemas/Beside/oneOf"),
            unsupported("/components/schemas/Child/discriminator"),
            unsupported("/components/schemas/Constant/oneOf"),
            unsupported("/components/schemas/Encoded/contentEncoding"),
            unsupported("/components/schemas/Flag/format"),
            unsupported("/components/schemas/Image/contentMediaType"),
            unsupported("/components/schemas/List/format"),
            unsupported("/components/schemas/Listed/anyOf"),
            unsupported("/components/schemas/Media/contentMediaType"),
            unsupported("/components/schemas/Member/allOf/1/discriminator"),
            unsupported("/components/schemas/Mixed/type"),
            unsupported("/components/schemas/Object/format"),
            unsupported("/components/schemas/Shared/format"),
            unsupported("/components/schemas/Single/discriminator"),
            unsupported("/components/schemas/Tagged/discriminator"),
            unsupported("/components/schemas/Untyped/format"),
            unsupported("/components/schemas/Values/discriminator"),
        ]
    );
}

#[test]
fn the_description_beside_a_reference_replaces_the_one_of_its_target() {
    let mut spec = document("3.1.0", &json!({}));
    spec["components"]["responses"] = json!({"Problem": {"description": "Failed"}});
    let reference = "#/components/responses/Problem";
    spec["paths"] = json!({"/a": {"get": {"responses": {
        "404": {"$ref": reference, "summary": "No effect on a response", "description": "Not found"},
        "500": {"$ref": reference},
        "503": {"$ref": reference, "headers": {}}
    }}}});
    let parsed = parse(&spec);
    let descriptions: Vec<_> = parsed.api.operations[0]
        .responses
        .iter()
        .map(|response| (&response.condition, response.description.as_deref()))
        .collect();
    assert_eq!(
        descriptions,
        [
            (&ResponseCondition::Status { code: 404 }, Some("Not found")),
            (&ResponseCondition::Status { code: 500 }, Some("Failed")),
            (&ResponseCondition::Status { code: 503 }, Some("Failed")),
        ]
    );
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Unsupported, "/paths/~1a/get/responses/503/headers")]
    );
}

/// A back end that only knows what the generators before the shared representation did.
const JSON_ONLY: Support = Support {
    methods: &[
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
    ],
    request_bodies: &[MediaKind::Json],
    response_bodies: &[MediaKind::Json],
};

const EVERYTHING: Support = Support {
    methods: &[
        HttpMethod::Get,
        HttpMethod::Post,
        HttpMethod::Put,
        HttpMethod::Patch,
        HttpMethod::Delete,
        HttpMethod::Head,
        HttpMethod::Options,
        HttpMethod::Trace,
    ],
    request_bodies: &[
        MediaKind::Json,
        MediaKind::Form,
        MediaKind::Multipart,
        MediaKind::Text,
        MediaKind::Other,
    ],
    response_bodies: &[
        MediaKind::Json,
        MediaKind::Form,
        MediaKind::Multipart,
        MediaKind::Text,
        MediaKind::Other,
    ],
};

/// Methods other than the common five, path items behind a `$ref` and bodies that are not JSON.
fn document_with_unusual_operations() -> Value {
    let schema = json!({"schema": {"type": "string"}});
    let csv = json!({"text/csv": schema, "application/json": schema});
    let mut spec = document("3.1.0", &json!({}));
    spec["components"]["pathItems"] = json!({"Shared": {"get": {"responses": {"200": {
        "description": "ok", "content": csv
    }}}}});
    spec["paths"] = json!({
        "/a": {
            "head": {"responses": {"200": {"description": "skipped with its body", "content": csv}}},
            "options": {"responses": {}},
            "trace": {"responses": {}},
            "post": {"requestBody": {"content": {"application/xml": schema}}, "responses": {}}
        },
        "/external": {"$ref": "paths.yaml#/external"},
        "/local": {"$ref": "#/components/pathItems/Shared"}
    });
    spec
}

#[test]
fn skipped_methods_path_items_and_bodies_are_reported_with_their_pointer() {
    let parsed = parse(&document_with_unusual_operations());
    // The representation carries all of them except the path item in another document.
    let external = (DiagnosticKind::ExternalReference, "/paths/~1external");
    assert_eq!(found(&parsed), [external]);
    assert_eq!(parsed.api.operations.len(), 5);
    assert_eq!(found(&parsed.clone().supported_by(&EVERYTHING)), [external]);

    let reported = parsed.supported_by(&JSON_ONLY);
    let mut diagnostics = found(&reported);
    diagnostics.sort_by_key(|(_, pointer)| *pointer);
    let unsupported = |pointer| (DiagnosticKind::Unsupported, pointer);
    assert_eq!(
        diagnostics,
        [
            unsupported("/components/pathItems/Shared/get/responses/200/content/text~1csv"),
            unsupported("/paths/~1a/head"),
            unsupported("/paths/~1a/options"),
            unsupported("/paths/~1a/post/requestBody/content/application~1xml"),
            unsupported("/paths/~1a/trace"),
            external,
        ]
    );
}

#[test]
fn strict_turns_every_diagnostic_into_one_error() {
    let clean = parse(&document("3.1.0", &json!({"T": {"type": "string"}})));
    assert_eq!(clean.clone().strict().expect("no diagnostics"), clean);

    let reported = parse(&document_with_unusual_operations()).supported_by(&JSON_ONLY);
    let expected = reported.diagnostics.clone();
    let error = reported.strict().expect_err("there are diagnostics");
    let message = error.to_string();
    for diagnostic in &expected {
        assert!(message.contains(&format!("\n- {diagnostic}")), "{message}");
    }
    let CodegenError::UnsupportedConstructs(diagnostics) = error else {
        panic!("expected the diagnostics, got {message}");
    };
    assert_eq!(diagnostics, expected);
    assert_eq!(diagnostics.len(), 6);
}

/// `expected_openapi.json` is what `spikard generate sql` writes for the documented example.
#[test]
fn the_document_of_generate_sql_is_fully_supported() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/sql_handlers/expected_openapi.json");
    let text = fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    let parsed = openapi::parse(&text)
        .map(|parsed| parsed.supported_by(&JSON_ONLY))
        .and_then(Parsed::strict)
        .unwrap_or_else(|error| panic!("{error}"));

    let mut ids: Vec<_> = parsed
        .api
        .operations
        .iter()
        .map(|operation| operation.id.as_str())
        .collect();
    ids.sort_unstable();
    assert_eq!(ids, ["CreateUser", "GetUser", "ListUsersByStatus"]);
    for row in [
        "GetUserResponse200",
        "ListUsersByStatusResponse200Item",
        "CreateUserRequest",
    ] {
        assert_eq!(
            field(&parsed, row, "name").schema,
            nullable(Type::String { format: None }),
            "{row}"
        );
        assert!(!field(&parsed, row, "email").schema.facets.nullable, "{row}");
    }
}
