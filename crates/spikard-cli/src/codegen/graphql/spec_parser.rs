//! GraphQL SDL and Introspection schema parsing and extraction.
//!
//! This module handles parsing GraphQL schemas from both SDL (Schema Definition Language)
//! and introspection JSON formats, extracting structured data for code generation including
//! types, fields, arguments, directives, and their relationships.

use crate::codegen::common::graphql_string;
use anyhow::{Context, Result, anyhow, bail};
use graphql_parser::schema::{
    Definition, DirectiveDefinition, Document, Field, InputValue, Type, TypeDefinition, TypeExtension, parse_schema,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::path::Path;

/// Parsed GraphQL schema representation
///
/// The root types are not in `types`. They are always called `Query`, `Mutation` and `Subscription`:
/// the parser renames them if the schema definition gives them other names.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLSchema {
    /// Map of type names to their definitions
    pub types: BTreeMap<String, GraphQLType>,
    /// Query root type fields
    pub queries: Vec<GraphQLField>,
    /// Mutation root type fields (if mutations are supported)
    pub mutations: Vec<GraphQLField>,
    /// Subscription root type fields (if subscriptions are supported)
    pub subscriptions: Vec<GraphQLField>,
    /// Custom directives defined in the schema
    pub directives: Vec<GraphQLDirective>,
    /// Schema description
    pub description: Option<String>,
}

/// Represents a GraphQL type definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLType {
    /// Type name (e.g., "User", "Post")
    pub name: String,
    /// The kind of type (Object, Interface, Union, Enum, `InputObject`, Scalar)
    pub kind: TypeKind,
    /// Fields for Object and Interface types
    pub fields: Vec<GraphQLField>,
    /// Type description from schema
    pub description: Option<String>,
    /// Possible types for Union or Interface implementations
    pub possible_types: Vec<String>,
    /// Interfaces that an Object or Interface type implements
    #[serde(default)]
    pub interfaces: Vec<String>,
    /// Enum values (for Enum types)
    pub enum_values: Vec<GraphQLEnumValue>,
    /// Input fields (for `InputObject` types)
    pub input_fields: Vec<GraphQLInputField>,
}

impl GraphQLType {
    const fn new(name: String, kind: TypeKind, description: Option<String>) -> Self {
        Self {
            name,
            kind,
            fields: Vec::new(),
            description,
            possible_types: Vec::new(),
            interfaces: Vec::new(),
            enum_values: Vec::new(),
            input_fields: Vec::new(),
        }
    }
}

/// GraphQL type category
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum TypeKind {
    /// Object type with named fields
    Object,
    /// Interface type (abstract)
    Interface,
    /// Union type (multiple possible types)
    Union,
    /// Enumeration type
    Enum,
    /// Input object type
    InputObject,
    /// Scalar type (built-in or custom)
    Scalar,
    /// List wrapper type
    List,
    /// Non-null wrapper type
    NonNull,
}

/// Represents a GraphQL field (on Object or Interface types)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLField {
    /// Field name
    pub name: String,
    /// Field return type name
    pub type_name: String,
    /// Whether the field returns a list
    pub is_list: bool,
    /// Whether list items are nullable (only meaningful if `is_list` is true)
    pub list_item_nullable: bool,
    /// Whether the field is nullable (default true)
    pub is_nullable: bool,
    /// Field arguments
    pub arguments: Vec<GraphQLArgument>,
    /// Field description
    pub description: Option<String>,
    /// Deprecation reason (if deprecated)
    pub deprecation_reason: Option<String>,
}

/// Represents a GraphQL field argument
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLArgument {
    /// Argument name
    pub name: String,
    /// Argument type name
    pub type_name: String,
    /// Whether argument is nullable
    pub is_nullable: bool,
    /// Whether argument type is a list
    pub is_list: bool,
    /// Whether list items are nullable (only meaningful if `is_list` is true)
    pub list_item_nullable: bool,
    /// Default value as string (e.g., "10", "\"default\"")
    pub default_value: Option<String>,
    /// Argument description
    pub description: Option<String>,
}

/// Represents a GraphQL directive
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLDirective {
    /// Directive name (without @)
    pub name: String,
    /// Locations where directive can be used
    pub locations: Vec<String>,
    /// Directive arguments
    pub arguments: Vec<GraphQLArgument>,
    /// Directive description
    pub description: Option<String>,
    /// Whether one location can have the directive more than once
    #[serde(default)]
    pub repeatable: bool,
}

/// Represents an enum value
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLEnumValue {
    /// Enum value name
    pub name: String,
    /// Enum value description
    pub description: Option<String>,
    /// Whether this value is deprecated
    pub is_deprecated: bool,
    /// Deprecation reason
    pub deprecation_reason: Option<String>,
}

/// Represents an input field (for `InputObject` types)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GraphQLInputField {
    /// Field name
    pub name: String,
    /// Field type name
    pub type_name: String,
    /// Whether field is nullable
    pub is_nullable: bool,
    /// Whether field type is a list
    pub is_list: bool,
    /// Whether list items are nullable (only meaningful if `is_list` is true)
    pub list_item_nullable: bool,
    /// Default value as string
    pub default_value: Option<String>,
    /// Field description
    pub description: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionEnvelope {
    #[serde(rename = "__schema")]
    schema: Option<IntrospectionSchemaDoc>,
    data: Option<IntrospectionData>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionData {
    #[serde(rename = "__schema")]
    schema: IntrospectionSchemaDoc,
}

#[derive(Debug, Deserialize)]
struct IntrospectionSchemaDoc {
    description: Option<String>,
    #[serde(rename = "queryType")]
    query_type: Option<IntrospectionNamedTypeRef>,
    #[serde(rename = "mutationType")]
    mutation_type: Option<IntrospectionNamedTypeRef>,
    #[serde(rename = "subscriptionType")]
    subscription_type: Option<IntrospectionNamedTypeRef>,
    types: Vec<IntrospectionTypeDef>,
    directives: Vec<IntrospectionDirectiveDef>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionNamedTypeRef {
    name: String,
}

#[derive(Debug, Deserialize)]
struct IntrospectionTypeDef {
    kind: String,
    name: Option<String>,
    description: Option<String>,
    fields: Option<Vec<IntrospectionFieldDef>>,
    #[serde(rename = "inputFields")]
    input_fields: Option<Vec<IntrospectionInputValueDef>>,
    #[serde(rename = "enumValues")]
    enum_values: Option<Vec<IntrospectionEnumValueDef>>,
    #[serde(rename = "possibleTypes")]
    possible_types: Option<Vec<IntrospectionNamedTypeRef>>,
    interfaces: Option<Vec<IntrospectionNamedTypeRef>>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionFieldDef {
    name: String,
    description: Option<String>,
    args: Vec<IntrospectionInputValueDef>,
    #[serde(rename = "type")]
    field_type: IntrospectionTypeRef,
    #[serde(rename = "isDeprecated", default)]
    is_deprecated: bool,
    #[serde(rename = "deprecationReason")]
    deprecation_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionInputValueDef {
    name: String,
    description: Option<String>,
    #[serde(rename = "type")]
    value_type: IntrospectionTypeRef,
    #[serde(rename = "defaultValue")]
    default_value: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionEnumValueDef {
    name: String,
    description: Option<String>,
    #[serde(rename = "isDeprecated", default)]
    is_deprecated: bool,
    #[serde(rename = "deprecationReason")]
    deprecation_reason: Option<String>,
}

#[derive(Debug, Deserialize)]
struct IntrospectionDirectiveDef {
    name: String,
    description: Option<String>,
    locations: Vec<String>,
    args: Vec<IntrospectionInputValueDef>,
    #[serde(rename = "isRepeatable", default)]
    repeatable: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct IntrospectionTypeRef {
    kind: String,
    name: Option<String>,
    #[serde(rename = "ofType")]
    of_type: Option<Box<Self>>,
}

/// Parse GraphQL SDL from a file
///
/// # Arguments
/// * `path` - Path to .graphql or .gql file containing SDL
///
/// # Returns
/// Parsed `GraphQLSchema` or error
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_graphql_sdl(path: &Path) -> Result<GraphQLSchema> {
    let content =
        fs::read_to_string(path).with_context(|| format!("Failed to read GraphQL SDL file: {}", path.display()))?;

    parse_graphql_sdl_string(&content).with_context(|| format!("Failed to parse GraphQL SDL from {}", path.display()))
}

/// Parse GraphQL SDL from a string
///
/// Type extensions are merged into the types that they extend, and the schema definition names the
/// root types.
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_graphql_sdl_string(content: &str) -> Result<GraphQLSchema> {
    let doc: Document<String> = parse_schema(content).map_err(|e| anyhow!("GraphQL parsing error: {e}"))?;

    let mut directives = Vec::new();
    let mut roots = None;
    let mut definitions: Vec<TypeDefinition<String>> = Vec::new();
    let mut positions: BTreeMap<String, usize> = BTreeMap::new();
    let mut extensions = Vec::new();
    for definition in doc.definitions {
        match definition {
            Definition::DirectiveDefinition(directive) => directives.push(extract_directive(&directive)?),
            Definition::SchemaDefinition(definition) => {
                let names = RootNames {
                    query: definition.query,
                    mutation: definition.mutation,
                    subscription: definition.subscription,
                };
                if roots.replace(names).is_some() {
                    bail!("Duplicate schema definition: the schema has more than one `schema {{ ... }}` block");
                }
            }
            Definition::TypeDefinition(definition) => {
                let name = definition_name(&definition).to_string();
                if positions.contains_key(&name) {
                    bail!("Duplicate type definition: '{name}' is defined more than once in the schema");
                }
                positions.insert(name, definitions.len());
                definitions.push(definition);
            }
            Definition::TypeExtension(extension) => extensions.push(extension),
        }
    }
    for extension in extensions {
        let name = extension_name(&extension);
        let base = positions
            .get(name)
            .and_then(|position| definitions.get_mut(*position))
            .ok_or_else(|| anyhow!("Type extension of '{name}', which the schema does not define"))?;
        extend_type(base, extension)?;
    }

    let mut schema = GraphQLSchema {
        types: BTreeMap::new(),
        queries: Vec::new(),
        mutations: Vec::new(),
        subscriptions: Vec::new(),
        directives,
        description: None,
    };
    let mut order = Vec::with_capacity(definitions.len());
    for definition in &definitions {
        let gql_type = extract_type(definition)?;
        order.push(gql_type.name.clone());
        schema.types.insert(gql_type.name.clone(), gql_type);
    }
    let roots = roots.unwrap_or_else(|| RootNames::by_convention(&schema));
    complete_schema(schema, &order, roots)
}

/// The names of the root types in the source schema.
#[derive(Debug)]
struct RootNames {
    query: Option<String>,
    mutation: Option<String>,
    subscription: Option<String>,
}

impl RootNames {
    /// The root types of a schema without a schema definition.
    fn by_convention(schema: &GraphQLSchema) -> Self {
        let defined = |name: &str| schema.types.contains_key(name).then(|| name.to_string());
        Self {
            query: defined("Query"),
            mutation: defined("Mutation"),
            subscription: defined("Subscription"),
        }
    }
}

/// Links the interfaces to the types in `order`, and takes the root types out of the other types.
fn complete_schema(mut schema: GraphQLSchema, order: &[String], roots: RootNames) -> Result<GraphQLSchema> {
    link_interfaces(&mut schema, order)?;
    assign_root_types(&mut schema, roots)?;

    if schema.types.is_empty() && schema.queries.is_empty() {
        return Err(anyhow!("Empty GraphQL schema - no types or queries defined"));
    }

    if schema.queries.is_empty() {
        return Err(anyhow!(
            "Invalid GraphQL schema - Query type is required by the GraphQL specification.\n\
             Add a Query type to your schema:\n\
             type Query {{\n  hello: String!\n}}"
        ));
    }

    Ok(schema)
}

/// Adds every object type to the possible types of the interfaces that it implements.
fn link_interfaces(schema: &mut GraphQLSchema, order: &[String]) -> Result<()> {
    for name in order {
        let Some(definition) = schema.types.get(name) else {
            continue;
        };
        let is_object = definition.kind == TypeKind::Object;
        for interface_name in definition.interfaces.clone() {
            let interface = schema
                .types
                .get_mut(&interface_name)
                .filter(|interface| interface.kind == TypeKind::Interface)
                .ok_or_else(|| {
                    anyhow!(
                        "Type '{name}' implements '{interface_name}', which the schema does not define as an interface"
                    )
                })?;
            if is_object && !interface.possible_types.contains(name) {
                interface.possible_types.push(name.clone());
            }
        }
    }
    Ok(())
}

/// Moves the fields of the root types into the schema. The generators know these types only as
/// `Query`, `Mutation` and `Subscription`, so references to a root type get that name.
fn assign_root_types(schema: &mut GraphQLSchema, roots: RootNames) -> Result<()> {
    let mut canonical_names = BTreeMap::new();
    for (operation, canonical, root) in [
        ("query", "Query", roots.query),
        ("mutation", "Mutation", roots.mutation),
        ("subscription", "Subscription", roots.subscription),
    ] {
        let Some(name) = root else {
            continue;
        };
        let fields = match schema.types.remove(&name) {
            Some(definition) if definition.kind == TypeKind::Object => definition.fields,
            _ => bail!("The {operation} root type '{name}' is not an object type of its own in the schema"),
        };
        match operation {
            "query" => schema.queries = fields,
            "mutation" => schema.mutations = fields,
            _ => schema.subscriptions = fields,
        }
        canonical_names.insert(name, canonical);
    }
    for (name, canonical) in &canonical_names {
        if schema.types.contains_key(*canonical) {
            bail!(
                "The generated code calls the root type '{name}' '{canonical}', but the schema has another type \
                 with that name. Rename the type '{canonical}'"
            );
        }
    }
    canonical_names.retain(|name, canonical| name.as_str() != *canonical);
    if canonical_names.is_empty() {
        return Ok(());
    }

    let rename = |name: &mut String| {
        if let Some(canonical) = canonical_names.get(name.as_str()) {
            *name = (*canonical).to_string();
        }
    };
    for definition in schema.types.values_mut() {
        definition.possible_types.iter_mut().for_each(rename);
        definition
            .fields
            .iter_mut()
            .for_each(|field| rename(&mut field.type_name));
    }
    for fields in [&mut schema.queries, &mut schema.mutations, &mut schema.subscriptions] {
        for field in fields.iter_mut() {
            rename(&mut field.type_name);
        }
    }
    Ok(())
}

fn definition_name<'a>(definition: &'a TypeDefinition<'_, String>) -> &'a str {
    match definition {
        TypeDefinition::Scalar(definition) => &definition.name,
        TypeDefinition::Object(definition) => &definition.name,
        TypeDefinition::Interface(definition) => &definition.name,
        TypeDefinition::Union(definition) => &definition.name,
        TypeDefinition::Enum(definition) => &definition.name,
        TypeDefinition::InputObject(definition) => &definition.name,
    }
}

fn extension_name<'a>(extension: &'a TypeExtension<'_, String>) -> &'a str {
    match extension {
        TypeExtension::Scalar(extension) => &extension.name,
        TypeExtension::Object(extension) => &extension.name,
        TypeExtension::Interface(extension) => &extension.name,
        TypeExtension::Union(extension) => &extension.name,
        TypeExtension::Enum(extension) => &extension.name,
        TypeExtension::InputObject(extension) => &extension.name,
    }
}

/// Merges an extension into the type that it extends.
#[expect(
    clippy::needless_pass_by_ref_mut,
    reason = "the match on the tuple changes `base`, which the lint does not see"
)]
fn extend_type<'a>(base: &mut TypeDefinition<'a, String>, extension: TypeExtension<'a, String>) -> Result<()> {
    match (base, extension) {
        // An extension of a scalar holds only directives, and the model has no applied directives.
        (TypeDefinition::Scalar(_), TypeExtension::Scalar(_)) => Ok(()),
        (TypeDefinition::Object(base), TypeExtension::Object(extension)) => {
            let name = &base.name;
            extend_members(name, &mut base.fields, extension.fields, |field| &field.name)?;
            extend_members(
                name,
                &mut base.implements_interfaces,
                extension.implements_interfaces,
                |interface| interface,
            )
        }
        (TypeDefinition::Interface(base), TypeExtension::Interface(extension)) => {
            let name = &base.name;
            extend_members(name, &mut base.fields, extension.fields, |field| &field.name)?;
            extend_members(
                name,
                &mut base.implements_interfaces,
                extension.implements_interfaces,
                |interface| interface,
            )
        }
        (TypeDefinition::Union(base), TypeExtension::Union(extension)) => {
            extend_members(&base.name, &mut base.types, extension.types, |member| member)
        }
        (TypeDefinition::Enum(base), TypeExtension::Enum(extension)) => {
            extend_members(&base.name, &mut base.values, extension.values, |value| &value.name)
        }
        (TypeDefinition::InputObject(base), TypeExtension::InputObject(extension)) => {
            extend_members(&base.name, &mut base.fields, extension.fields, |field| &field.name)
        }
        (base, _) => bail!(
            "Type extension of '{}' has another kind than the type that it extends",
            definition_name(base)
        ),
    }
}

fn extend_members<T>(type_name: &str, members: &mut Vec<T>, added: Vec<T>, name: impl Fn(&T) -> &String) -> Result<()> {
    for member in added {
        if members.iter().any(|existing| name(existing) == name(&member)) {
            bail!(
                "Type extension of '{type_name}' repeats '{}', which the type already has",
                name(&member)
            );
        }
        members.push(member);
    }
    Ok(())
}

fn extract_type(definition: &TypeDefinition<String>) -> Result<GraphQLType> {
    Ok(match definition {
        TypeDefinition::Object(object) => GraphQLType {
            fields: extract_fields(&object.name, &object.fields)?,
            interfaces: object.implements_interfaces.clone(),
            ..GraphQLType::new(object.name.clone(), TypeKind::Object, object.description.clone())
        },
        TypeDefinition::Interface(interface) => GraphQLType {
            fields: extract_fields(&interface.name, &interface.fields)?,
            interfaces: interface.implements_interfaces.clone(),
            ..GraphQLType::new(
                interface.name.clone(),
                TypeKind::Interface,
                interface.description.clone(),
            )
        },
        TypeDefinition::Union(union) => GraphQLType {
            possible_types: union.types.clone(),
            ..GraphQLType::new(union.name.clone(), TypeKind::Union, union.description.clone())
        },
        TypeDefinition::Enum(enum_type) => GraphQLType {
            enum_values: enum_type
                .values
                .iter()
                .map(|value| GraphQLEnumValue {
                    name: value.name.clone(),
                    description: value.description.clone(),
                    is_deprecated: value.directives.iter().any(|d| d.name == "deprecated"),
                    deprecation_reason: extract_deprecation_reason(&value.directives),
                })
                .collect(),
            ..GraphQLType::new(enum_type.name.clone(), TypeKind::Enum, enum_type.description.clone())
        },
        TypeDefinition::InputObject(input) => GraphQLType {
            input_fields: input
                .fields
                .iter()
                .map(|field| {
                    ensure_supported_type(&format!("{}.{}", input.name, field.name), &field.value_type)?;
                    Ok(GraphQLInputField {
                        name: field.name.clone(),
                        type_name: extract_bare_type_name(&field.value_type),
                        is_nullable: is_nullable_type(&field.value_type),
                        is_list: is_list_type(&field.value_type),
                        list_item_nullable: extract_list_item_nullability(&field.value_type),
                        default_value: field.default_value.as_ref().map(format_default_value),
                        description: field.description.clone(),
                    })
                })
                .collect::<Result<_>>()?,
            ..GraphQLType::new(input.name.clone(), TypeKind::InputObject, input.description.clone())
        },
        TypeDefinition::Scalar(scalar) => {
            GraphQLType::new(scalar.name.clone(), TypeKind::Scalar, scalar.description.clone())
        }
    })
}

/// Auto-detect format and parse GraphQL schema
///
/// # Arguments
/// * `path` - Path to schema file (.graphql, .gql, or .json)
///
/// # Returns
/// Parsed `GraphQLSchema` or error
///
/// # Errors
///
/// Returns an error if the schema cannot be read, is not valid, or uses an unsupported construct.
pub fn parse_graphql_schema(path: &Path) -> Result<GraphQLSchema> {
    let ext = path.extension().and_then(OsStr::to_str).map(str::to_lowercase);

    match ext.as_deref() {
        Some("json") => {
            let content = fs::read_to_string(path)?;
            if let Ok(value) = serde_json::from_str::<Value>(&content)
                && (value.get("__schema").is_some() || value.get("data").is_some())
            {
                return parse_graphql_introspection_value(&value);
            }
            parse_graphql_sdl_string(&content)
        }
        Some("graphql" | "gql") => parse_graphql_sdl(path),
        _ => {
            let content =
                fs::read_to_string(path).with_context(|| format!("Failed to read file: {}", path.display()))?;

            if content.trim().starts_with('{') {
                let value: Value = serde_json::from_str(&content)
                    .with_context(|| format!("Failed to parse as JSON: {}", path.display()))?;
                parse_graphql_introspection_value(&value)
            } else {
                parse_graphql_sdl_string(&content)
            }
        }
    }
}

/// Parse GraphQL introspection JSON (internal - not exposed in mod.rs)
#[allow(dead_code)]
fn parse_graphql_introspection(path: &Path) -> Result<GraphQLSchema> {
    let content = fs::read_to_string(path)
        .with_context(|| format!("Failed to read GraphQL introspection file: {}", path.display()))?;

    let value: Value =
        serde_json::from_str(&content).with_context(|| format!("Failed to parse JSON from {}", path.display()))?;

    parse_graphql_introspection_value(&value)
}

/// Parse GraphQL introspection from a `serde_json` Value (internal - not exposed in mod.rs)
fn parse_graphql_introspection_value(value: &Value) -> Result<GraphQLSchema> {
    let envelope: IntrospectionEnvelope =
        serde_json::from_value(value.clone()).context("Failed to deserialize GraphQL introspection JSON")?;

    let introspection = envelope
        .schema
        .or_else(|| envelope.data.map(|data| data.schema))
        .ok_or_else(|| anyhow!("GraphQL introspection JSON must contain '__schema' or 'data.__schema'"))?;

    let roots = RootNames {
        query: introspection.query_type.map(|t| t.name),
        mutation: introspection.mutation_type.map(|t| t.name),
        subscription: introspection.subscription_type.map(|t| t.name),
    };

    let mut schema = GraphQLSchema {
        types: BTreeMap::new(),
        queries: Vec::new(),
        mutations: Vec::new(),
        subscriptions: Vec::new(),
        directives: introspection
            .directives
            .into_iter()
            .map(|directive| {
                Ok(GraphQLDirective {
                    name: directive.name,
                    locations: directive.locations,
                    arguments: directive
                        .args
                        .into_iter()
                        .map(introspection_argument_to_graphql)
                        .collect::<Result<Vec<_>>>()?,
                    description: directive.description,
                    repeatable: directive.repeatable,
                })
            })
            .collect::<Result<Vec<_>>>()?,
        description: introspection.description,
    };

    let mut order = Vec::new();
    for type_def in introspection.types {
        let Some(name) = type_def.name.clone() else {
            continue;
        };

        if name.starts_with("__") {
            continue;
        }

        let kind = introspection_kind_to_type_kind(&type_def.kind)?;
        let gql_type = GraphQLType {
            name: name.clone(),
            kind,
            fields: type_def
                .fields
                .unwrap_or_default()
                .into_iter()
                .map(introspection_field_to_graphql)
                .collect::<Result<Vec<_>>>()?,
            description: type_def.description,
            possible_types: type_def
                .possible_types
                .unwrap_or_default()
                .into_iter()
                .map(|possible| possible.name)
                .collect(),
            interfaces: type_def
                .interfaces
                .unwrap_or_default()
                .into_iter()
                .map(|interface| interface.name)
                .collect(),
            enum_values: type_def
                .enum_values
                .unwrap_or_default()
                .into_iter()
                .map(|value| GraphQLEnumValue {
                    name: value.name,
                    description: value.description,
                    is_deprecated: value.is_deprecated,
                    deprecation_reason: value.deprecation_reason,
                })
                .collect(),
            input_fields: type_def
                .input_fields
                .unwrap_or_default()
                .into_iter()
                .map(introspection_input_field_to_graphql)
                .collect::<Result<Vec<_>>>()?,
        };

        if schema.types.insert(name.clone(), gql_type).is_some() {
            return Err(anyhow!(
                "Duplicate type definition: '{name}' is defined more than once in the schema"
            ));
        }
        order.push(name);
    }

    ensure_valid_names(&schema)?;
    complete_schema(schema, &order, roots)
}

/// The SDL grammar only admits names, but introspection JSON can hold any string.
fn ensure_valid_names(schema: &GraphQLSchema) -> Result<()> {
    let types = schema.types.values();
    let fields = types.clone().flat_map(|definition| &definition.fields);
    let arguments = fields
        .clone()
        .flat_map(|field| &field.arguments)
        .chain(schema.directives.iter().flat_map(|directive| &directive.arguments));
    let inputs = types.clone().flat_map(|definition| &definition.input_fields);

    let names = types
        .clone()
        .flat_map(|definition| {
            std::iter::once(&definition.name)
                .chain(&definition.possible_types)
                .chain(&definition.interfaces)
        })
        .chain(types.flat_map(|definition| definition.enum_values.iter().map(|value| &value.name)))
        .chain(fields.flat_map(|field| [&field.name, &field.type_name]))
        .chain(arguments.flat_map(|argument| [&argument.name, &argument.type_name]))
        .chain(inputs.flat_map(|input| [&input.name, &input.type_name]))
        .chain(
            schema
                .directives
                .iter()
                .flat_map(|directive| std::iter::once(&directive.name).chain(&directive.locations)),
        );
    for name in names {
        if !is_graphql_name(name) {
            return Err(anyhow!("Invalid GraphQL name in the introspection JSON: {name:?}"));
        }
    }
    Ok(())
}

fn is_graphql_name(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|rest| rest.is_ascii_alphanumeric() || rest == '_')
}

fn introspection_kind_to_type_kind(kind: &str) -> Result<TypeKind> {
    match kind {
        "OBJECT" => Ok(TypeKind::Object),
        "INTERFACE" => Ok(TypeKind::Interface),
        "UNION" => Ok(TypeKind::Union),
        "ENUM" => Ok(TypeKind::Enum),
        "INPUT_OBJECT" => Ok(TypeKind::InputObject),
        "SCALAR" => Ok(TypeKind::Scalar),
        other => Err(anyhow!("Unsupported GraphQL introspection type kind: {other}")),
    }
}

fn introspection_field_to_graphql(field: IntrospectionFieldDef) -> Result<GraphQLField> {
    Ok(GraphQLField {
        name: field.name,
        type_name: introspection_bare_type_name(&field.field_type)?,
        is_list: introspection_is_list_type(&field.field_type),
        list_item_nullable: introspection_list_item_nullable(&field.field_type),
        is_nullable: introspection_is_nullable_type(&field.field_type),
        arguments: field
            .args
            .into_iter()
            .map(introspection_argument_to_graphql)
            .collect::<Result<Vec<_>>>()?,
        description: field.description,
        deprecation_reason: if field.is_deprecated {
            field.deprecation_reason.or_else(|| Some("Deprecated".to_string()))
        } else {
            field.deprecation_reason
        },
    })
}

fn introspection_argument_to_graphql(arg: IntrospectionInputValueDef) -> Result<GraphQLArgument> {
    Ok(GraphQLArgument {
        name: arg.name,
        type_name: introspection_bare_type_name(&arg.value_type)?,
        is_nullable: introspection_is_nullable_type(&arg.value_type),
        is_list: introspection_is_list_type(&arg.value_type),
        list_item_nullable: introspection_list_item_nullable(&arg.value_type),
        default_value: arg.default_value,
        description: arg.description,
    })
}

fn introspection_input_field_to_graphql(field: IntrospectionInputValueDef) -> Result<GraphQLInputField> {
    Ok(GraphQLInputField {
        name: field.name,
        type_name: introspection_bare_type_name(&field.value_type)?,
        is_nullable: introspection_is_nullable_type(&field.value_type),
        is_list: introspection_is_list_type(&field.value_type),
        list_item_nullable: introspection_list_item_nullable(&field.value_type),
        default_value: field.default_value,
        description: field.description,
    })
}

/// The named type inside a type reference, which is at most one list deep.
fn introspection_bare_type_name(type_ref: &IntrospectionTypeRef) -> Result<String> {
    let mut in_list = false;
    let mut current = type_ref;
    loop {
        if let Some(name) = &current.name {
            return Ok(name.clone());
        }
        if current.kind == "LIST" && std::mem::replace(&mut in_list, true) {
            bail!("Unsupported GraphQL type in the introspection JSON: a list of lists");
        }
        current = current
            .of_type
            .as_deref()
            .ok_or_else(|| anyhow!("Invalid GraphQL introspection type reference: missing terminal named type"))?;
    }
}

fn introspection_is_nullable_type(type_ref: &IntrospectionTypeRef) -> bool {
    type_ref.kind != "NON_NULL"
}

fn introspection_is_list_type(type_ref: &IntrospectionTypeRef) -> bool {
    match type_ref.kind.as_str() {
        "LIST" => true,
        "NON_NULL" => type_ref.of_type.as_deref().is_some_and(introspection_is_list_type),
        _ => false,
    }
}

fn introspection_list_item_nullable(type_ref: &IntrospectionTypeRef) -> bool {
    match type_ref.kind.as_str() {
        "NON_NULL" => type_ref.of_type.as_deref().is_none_or(introspection_list_item_nullable),
        "LIST" => type_ref.of_type.as_deref().is_none_or(introspection_is_nullable_type),
        _ => true,
    }
}

/// Format a GraphQL default value as a proper GraphQL literal
/// Converts `graphql_parser` Value types to their GraphQL string representation
/// Examples:
/// - IntValue(10) -> "10"
/// - StringValue("hello") -> "\"hello\""
/// - BooleanValue(true) -> "true"
/// - EnumValue("ACTIVE") -> "ACTIVE"
/// - `ListValue`([1, 2, 3]) -> "[1, 2, 3]"
fn format_default_value(value: &graphql_parser::schema::Value<String>) -> String {
    use graphql_parser::schema::Value;

    match value {
        Value::Int(i) => i.as_i64().map_or_else(|| format!("{i:?}"), |num| format!("{num}")),
        Value::Float(f) => format!("{f}"),
        Value::String(s) => graphql_string(s),
        Value::Boolean(b) => format!("{b}"),
        Value::Null => "null".to_string(),
        Value::Enum(e) => e.clone(),
        Value::List(items) => {
            let formatted: Vec<String> = items.iter().map(format_default_value).collect();
            format!("[{}]", formatted.join(", "))
        }
        Value::Object(fields) => {
            let formatted: Vec<String> = fields
                .iter()
                .map(|(k, v)| format!("{}: {}", k, format_default_value(v)))
                .collect();
            format!("{{{}}}", formatted.join(", "))
        }
        _ => format!("{value:?}"),
    }
}

/// Extract deprecation reason from directive arguments
fn extract_deprecation_reason(directives: &[graphql_parser::schema::Directive<String>]) -> Option<String> {
    directives.iter().find(|d| d.name == "deprecated").and_then(|d| {
        d.arguments
            .iter()
            .find(|(arg_name, _)| arg_name == "reason")
            .and_then(|(_, value)| match value {
                graphql_parser::schema::Value::String(s) => Some(s.clone()),
                _ => None,
            })
            .or_else(|| Some("Deprecated".to_string()))
    })
}

/// Extract a directive definition (SDL)
fn extract_directive(directive: &DirectiveDefinition<String>) -> Result<GraphQLDirective> {
    Ok(GraphQLDirective {
        name: directive.name.clone(),
        locations: directive
            .locations
            .iter()
            .map(|location| location.as_str().to_string())
            .collect(),
        arguments: extract_arguments(&format!("@{}", directive.name), &directive.arguments)?,
        description: directive.description.clone(),
        repeatable: directive.repeatable,
    })
}

/// Extract the fields of an Object or Interface type definition (SDL)
fn extract_fields(type_name: &str, fields: &[Field<String>]) -> Result<Vec<GraphQLField>> {
    fields
        .iter()
        .map(|field| {
            let place = format!("{type_name}.{}", field.name);
            ensure_supported_type(&place, &field.field_type)?;
            Ok(GraphQLField {
                name: field.name.clone(),
                type_name: extract_bare_type_name(&field.field_type),
                is_list: is_list_type(&field.field_type),
                list_item_nullable: extract_list_item_nullability(&field.field_type),
                is_nullable: is_nullable_type(&field.field_type),
                arguments: extract_arguments(&place, &field.arguments)?,
                description: field.description.clone(),
                deprecation_reason: extract_deprecation_reason(&field.directives),
            })
        })
        .collect()
}

/// Extract the arguments of a field or a directive (SDL). `owner` names it in an error.
fn extract_arguments(owner: &str, arguments: &[InputValue<String>]) -> Result<Vec<GraphQLArgument>> {
    arguments
        .iter()
        .map(|argument| {
            ensure_supported_type(&format!("{owner}({}:)", argument.name), &argument.value_type)?;
            Ok(GraphQLArgument {
                name: argument.name.clone(),
                type_name: extract_bare_type_name(&argument.value_type),
                is_nullable: is_nullable_type(&argument.value_type),
                is_list: is_list_type(&argument.value_type),
                list_item_nullable: extract_list_item_nullability(&argument.value_type),
                default_value: argument.default_value.as_ref().map(format_default_value),
                description: argument.description.clone(),
            })
        })
        .collect()
}

/// The model holds one level of lists, so a list of lists would become a plain list.
fn ensure_supported_type(place: &str, value_type: &Type<String>) -> Result<()> {
    let mut depth = 0;
    let mut current = value_type;
    loop {
        match current {
            Type::NamedType(_) => return Ok(()),
            Type::NonNullType(inner) => current = inner,
            Type::ListType(inner) => {
                depth += 1;
                if depth > 1 {
                    bail!(
                        "Unsupported GraphQL type of '{place}': '{}' is a list of lists",
                        format_type(value_type)
                    );
                }
                current = inner;
            }
        }
    }
}

/// Format a GraphQL type for display
fn format_type(type_def: &Type<String>) -> String {
    match type_def {
        Type::NamedType(name) => name.clone(),
        Type::ListType(inner) => format!("[{}]", format_type(inner)),
        Type::NonNullType(inner) => format!("{}!", format_type(inner)),
    }
}

/// Extract the bare type name (e.g., "String" from "String!" or "[String!]!")
/// This should be used for `type_name` field to avoid double notation in SDL reconstruction
fn extract_bare_type_name(type_def: &graphql_parser::schema::Type<String>) -> String {
    match type_def {
        graphql_parser::schema::Type::NamedType(name) => name.clone(),
        graphql_parser::schema::Type::ListType(inner) => extract_bare_type_name(inner),
        graphql_parser::schema::Type::NonNullType(inner) => extract_bare_type_name(inner),
    }
}

/// Check if a type is nullable (not wrapped in `NonNull`)
const fn is_nullable_type(type_def: &graphql_parser::schema::Type<String>) -> bool {
    !matches!(type_def, graphql_parser::schema::Type::NonNullType(_))
}

/// Check if a type is a list
fn is_list_type(type_def: &graphql_parser::schema::Type<String>) -> bool {
    match type_def {
        graphql_parser::schema::Type::ListType(_) => true,
        graphql_parser::schema::Type::NonNullType(inner) => is_list_type(inner),
        _ => false,
    }
}

/// Extract whether list items are nullable
/// For a type like [String!], returns false (items are non-null)
/// For a type like [String], returns true (items are nullable)
/// For non-list types, returns true (default)
fn extract_list_item_nullability(type_def: &graphql_parser::schema::Type<String>) -> bool {
    match type_def {
        graphql_parser::schema::Type::NonNullType(inner) => extract_list_item_nullability(inner),
        graphql_parser::schema::Type::ListType(inner) => is_nullable_type(inner),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn test_parse_simple_sdl() {
        let sdl = r"
            type Query {
                hello: String!
                user(id: ID!): User
            }

            type User {
                id: ID!
                name: String!
                email: String
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(!schema.queries.is_empty());
        assert_eq!(schema.queries[0].name, "hello");
        assert!(schema.types.contains_key("User"));
    }

    #[test]
    fn types_keep_one_order_across_runs() {
        let names: Vec<String> = (0..12).rev().map(|index| format!("Type{index:02}")).collect();
        let types: Vec<String> = names.iter().map(|name| format!("type {name} {{ id: ID! }}")).collect();
        let sdl = format!("type Query {{ first: Type00 }}\n{}", types.join("\n"));
        let schema = parse_graphql_sdl_string(&sdl).expect("Failed to parse SDL");
        let found: Vec<_> = schema.types.keys().filter(|name| name.starts_with("Type")).collect();
        assert_eq!(found.len(), 12);
        assert!(found.is_sorted());
    }

    #[test]
    fn test_parse_sdl_with_enum() {
        let sdl = r"
            type Query {
                users(status: UserStatus): [User!]!
            }

            enum UserStatus {
                ACTIVE
                INACTIVE
                PENDING
            }

            type User {
                id: ID!
                status: UserStatus!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(schema.types.contains_key("UserStatus"));
        let user_status = &schema.types["UserStatus"];
        assert_eq!(user_status.kind, TypeKind::Enum);
        assert_eq!(user_status.enum_values.len(), 3);
    }

    #[test]
    fn test_parse_sdl_with_input_object() {
        let sdl = r"
            type Query {
                createUser(input: CreateUserInput!): User!
            }

            input CreateUserInput {
                name: String!
                email: String!
                age: Int
            }

            type User {
                id: ID!
                name: String!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(schema.types.contains_key("CreateUserInput"));
        let input = &schema.types["CreateUserInput"];
        assert_eq!(input.kind, TypeKind::InputObject);
        assert_eq!(input.input_fields.len(), 3);
    }

    #[test]
    fn test_parse_sdl_with_interface() {
        let sdl = r"
            interface Node {
                id: ID!
            }

            type User implements Node {
                id: ID!
                name: String!
            }

            type Query {
                node(id: ID!): Node
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(schema.types.contains_key("Node"));
        let node = &schema.types["Node"];
        assert_eq!(node.kind, TypeKind::Interface);
    }

    #[test]
    fn test_parse_sdl_with_union() {
        let sdl = r"
            union SearchResult = User | Post

            type Query {
                search(query: String!): [SearchResult!]!
            }

            type User {
                id: ID!
                name: String!
            }

            type Post {
                id: ID!
                title: String!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(schema.types.contains_key("SearchResult"));
        let union = &schema.types["SearchResult"];
        assert_eq!(union.kind, TypeKind::Union);
        assert_eq!(union.possible_types.len(), 2);
    }

    #[test]
    fn test_parse_sdl_with_directives() {
        let sdl = r#"
            directive @auth(role: String!) on FIELD_DEFINITION

            type Query {
                adminUsers: [User!]! @auth(role: "admin")
            }

            type User {
                id: ID!
                name: String!
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        assert!(!schema.directives.is_empty());
        let auth_dir = schema
            .directives
            .iter()
            .find(|d| d.name == "auth")
            .expect("auth directive");
        assert_eq!(auth_dir.arguments.len(), 1);
    }

    #[test]
    fn test_nullable_and_list_detection() {
        let sdl = r"
            type Query {
                required: String!
                nullable: String
                list: [String!]!
                nullableList: [String!]
                listOfNullable: [String]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");

        let required = &schema.queries[0];
        assert!(!required.is_nullable);
        assert!(!required.is_list);

        let nullable = schema.queries.iter().find(|f| f.name == "nullable").unwrap();
        assert!(nullable.is_nullable);
        assert!(!nullable.is_list);

        let list = schema.queries.iter().find(|f| f.name == "list").unwrap();
        assert!(!list.is_nullable);
        assert!(list.is_list);

        let nullable_list = schema.queries.iter().find(|f| f.name == "nullableList").unwrap();
        assert!(nullable_list.is_nullable);
        assert!(nullable_list.is_list);
    }

    #[test]
    fn test_enum_deprecation_with_custom_reason() {
        let sdl = r#"
            enum Status {
                ACTIVE
                INACTIVE @deprecated(reason: "Use ARCHIVED instead")
                PENDING @deprecated
            }

            type Query {
                status: Status
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        let status_enum = &schema.types["Status"];
        assert_eq!(status_enum.enum_values.len(), 3);

        let active = &status_enum.enum_values[0];
        assert_eq!(active.name, "ACTIVE");
        assert!(!active.is_deprecated);
        assert!(active.deprecation_reason.is_none());

        let inactive = &status_enum.enum_values[1];
        assert_eq!(inactive.name, "INACTIVE");
        assert!(inactive.is_deprecated);
        assert_eq!(inactive.deprecation_reason, Some("Use ARCHIVED instead".to_string()));

        let pending = &status_enum.enum_values[2];
        assert_eq!(pending.name, "PENDING");
        assert!(pending.is_deprecated);
        assert_eq!(pending.deprecation_reason, Some("Deprecated".to_string()));
    }

    #[test]
    fn test_field_deprecation_with_custom_reason() {
        let sdl = r#"
            type User {
                id: ID!
                name: String!
                email: String @deprecated(reason: "Use emailAddress instead")
                oldField: String @deprecated
            }

            type Query {
                user(id: ID!): User
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        let user_type = &schema.types["User"];
        assert_eq!(user_type.fields.len(), 4);

        let id_field = &user_type.fields[0];
        assert_eq!(id_field.name, "id");
        assert!(id_field.deprecation_reason.is_none());

        let name_field = &user_type.fields[1];
        assert_eq!(name_field.name, "name");
        assert!(name_field.deprecation_reason.is_none());

        let email_field = &user_type.fields[2];
        assert_eq!(email_field.name, "email");
        assert_eq!(
            email_field.deprecation_reason,
            Some("Use emailAddress instead".to_string())
        );

        let old_field = &user_type.fields[3];
        assert_eq!(old_field.name, "oldField");
        assert_eq!(old_field.deprecation_reason, Some("Deprecated".to_string()));
    }

    #[test]
    fn test_interface_field_deprecation() {
        let sdl = r#"
            interface Node {
                id: ID!
                createdAt: String @deprecated(reason: "Use timestamp instead")
            }

            type Query {
                node(id: ID!): Node
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");
        let node_interface = &schema.types["Node"];
        assert_eq!(node_interface.fields.len(), 2);

        let id_field = &node_interface.fields[0];
        assert_eq!(id_field.name, "id");
        assert!(id_field.deprecation_reason.is_none());

        let created_at_field = &node_interface.fields[1];
        assert_eq!(created_at_field.name, "createdAt");
        assert_eq!(
            created_at_field.deprecation_reason,
            Some("Use timestamp instead".to_string())
        );
    }

    #[test]
    fn test_list_item_nullability_detection() {
        let sdl = r"
            type Query {
                listOfNullableStrings: [String]
                listOfNonNullStrings: [String!]
                nonNullListOfNullableStrings: [String]!
                nonNullListOfNonNullStrings: [String!]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse SDL");

        let list_nullable = schema
            .queries
            .iter()
            .find(|f| f.name == "listOfNullableStrings")
            .unwrap();
        assert!(list_nullable.is_nullable);
        assert!(list_nullable.is_list);
        assert!(list_nullable.list_item_nullable);

        let list_non_null = schema
            .queries
            .iter()
            .find(|f| f.name == "listOfNonNullStrings")
            .unwrap();
        assert!(list_non_null.is_nullable);
        assert!(list_non_null.is_list);
        assert!(!list_non_null.list_item_nullable);

        let non_null_list_nullable = schema
            .queries
            .iter()
            .find(|f| f.name == "nonNullListOfNullableStrings")
            .unwrap();
        assert!(!non_null_list_nullable.is_nullable);
        assert!(non_null_list_nullable.is_list);
        assert!(non_null_list_nullable.list_item_nullable);

        let non_null_list_non_null = schema
            .queries
            .iter()
            .find(|f| f.name == "nonNullListOfNonNullStrings")
            .unwrap();
        assert!(!non_null_list_non_null.is_nullable);
        assert!(non_null_list_non_null.is_list);
        assert!(!non_null_list_non_null.list_item_nullable);
    }

    #[test]
    fn an_introspection_name_that_is_no_graphql_name_is_rejected() {
        for (field, expected) in [
            ("hello", true),
            ("hello(): void {}; evil", false),
            ("", false),
            ("2fa", false),
        ] {
            let document = serde_json::json!({
                "__schema": {
                    "queryType": { "name": "Query" },
                    "types": [{
                        "kind": "OBJECT",
                        "name": "Query",
                        "fields": [{
                            "name": field,
                            "args": [],
                            "type": { "kind": "SCALAR", "name": "String" },
                            "isDeprecated": false
                        }]
                    }],
                    "directives": []
                }
            });
            assert_eq!(
                parse_graphql_introspection_value(&document).is_ok(),
                expected,
                "{field:?}"
            );
        }
    }

    #[test]
    fn test_empty_schema_rejected() {
        let sdl = r"
            directive @example on FIELD_DEFINITION
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Empty GraphQL schema"));
        assert!(error_msg.contains("no types or queries defined"));
    }

    #[test]
    fn test_schema_without_query_rejected() {
        let sdl = r"
            type Mutation {
                createUser(name: String!): User!
            }

            type User {
                id: ID!
                name: String!
            }
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Query type is required"));
        assert!(error_msg.contains("GraphQL specification"));
    }

    #[test]
    fn test_duplicate_type_definition_rejected() {
        let sdl = r"
            type Query {
                hello: String!
            }

            type User {
                id: ID!
                name: String!
            }

            type User {
                id: ID!
                email: String!
            }
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("User"));
        assert!(error_msg.contains("defined more than once"));
    }

    #[test]
    fn test_duplicate_enum_definition_rejected() {
        let sdl = r"
            enum Status {
                ACTIVE
                INACTIVE
            }

            type Query {
                status: Status!
            }

            enum Status {
                PENDING
                ARCHIVED
            }
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("Status"));
    }

    #[test]
    fn test_duplicate_scalar_definition_rejected() {
        let sdl = r"
            scalar DateTime

            type Query {
                now: DateTime!
            }

            scalar DateTime
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("DateTime"));
    }

    #[test]
    fn test_duplicate_interface_definition_rejected() {
        let sdl = r"
            interface Node {
                id: ID!
            }

            type Query {
                node(id: ID!): Node
            }

            interface Node {
                id: ID!
                createdAt: String!
            }
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("Node"));
    }

    #[test]
    fn test_duplicate_input_object_definition_rejected() {
        let sdl = r"
            input UserInput {
                name: String!
            }

            type Query {
                createUser(input: UserInput!): String!
            }

            input UserInput {
                email: String!
            }
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("UserInput"));
    }

    #[test]
    fn test_duplicate_union_definition_rejected() {
        let sdl = r"
            union SearchResult = User | Post

            type Query {
                search(query: String!): SearchResult!
            }

            type User {
                id: ID!
            }

            type Post {
                id: ID!
            }

            union SearchResult = User | Post | Comment
        ";

        let result = parse_graphql_sdl_string(sdl);
        assert!(result.is_err());
        let error_msg = format!("{}", result.unwrap_err());
        assert!(error_msg.contains("Duplicate type definition"));
        assert!(error_msg.contains("SearchResult"));
    }

    #[test]
    fn test_valid_schema_with_query_and_mutations() {
        let sdl = r"
            type Query {
                hello: String!
                user(id: ID!): User
            }

            type Mutation {
                createUser(name: String!): User!
            }

            type User {
                id: ID!
                name: String!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse valid SDL");
        assert!(!schema.queries.is_empty());
        assert!(!schema.mutations.is_empty());
        assert!(schema.types.contains_key("User"));
    }

    #[test]
    fn test_int_default_value() {
        let sdl = r"
            type Query {
                items(limit: Int = 10): [String!]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments.len(), 1);
        assert_eq!(query.arguments[0].default_value, Some("10".to_string()));
    }

    #[test]
    fn test_string_default_value() {
        let sdl = r#"
            type Query {
                search(query: String = "default"): [String!]!
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments[0].default_value, Some("\"default\"".to_string()));
    }

    #[test]
    fn test_boolean_default_value() {
        let sdl = r"
            type Query {
                items(active: Boolean = true): [String!]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments[0].default_value, Some("true".to_string()));
    }

    #[test]
    fn test_list_default_value() {
        let sdl = r#"
            type Query {
                filter(tags: [String!] = ["a", "b"]): [String!]!
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments[0].default_value, Some("[\"a\", \"b\"]".to_string()));
    }

    #[test]
    fn test_enum_default_value() {
        let sdl = r"
            enum Status {
                ACTIVE
                INACTIVE
            }

            type Query {
                users(status: Status = ACTIVE): [String!]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments[0].default_value, Some("ACTIVE".to_string()));
    }

    #[test]
    fn test_input_field_default_value() {
        let sdl = r#"
            input FilterInput {
                limit: Int = 100
                name: String = "test"
            }

            type Query {
                search(filter: FilterInput!): [String!]!
            }
        "#;

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let input = &schema.types["FilterInput"];
        assert_eq!(input.input_fields[0].default_value, Some("100".to_string()));
        assert_eq!(input.input_fields[1].default_value, Some("\"test\"".to_string()));
    }

    #[test]
    fn test_directive_argument_default_value() {
        let sdl = r"
            directive @cache(ttl: Int = 3600) on FIELD_DEFINITION

            type Query {
                cached: String!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let cache_dir = &schema.directives[0];
        assert_eq!(cache_dir.arguments[0].default_value, Some("3600".to_string()));
    }

    #[test]
    fn test_multiple_default_values() {
        let sdl = r"
            type Query {
                users(limit: Int = 10, offset: Int = 0): [String!]!
            }
        ";

        let schema = parse_graphql_sdl_string(sdl).expect("Failed to parse");
        let query = &schema.queries[0];
        assert_eq!(query.arguments.len(), 2);
        assert_eq!(query.arguments[0].default_value, Some("10".to_string()));
        assert_eq!(query.arguments[1].default_value, Some("0".to_string()));
    }

    #[allow(clippy::too_many_lines, reason = "one fixture and its assertions")]
    #[test]
    fn test_parse_graphql_introspection_value() {
        let introspection = json!({
            "__schema": {
                "description": "Test schema",
                "queryType": { "name": "Query" },
                "mutationType": { "name": "Mutation" },
                "subscriptionType": null,
                "directives": [
                    {
                        "name": "deprecated",
                        "description": "Marks deprecated fields",
                        "locations": ["FIELD_DEFINITION", "ENUM_VALUE"],
                        "args": [
                            {
                                "name": "reason",
                                "description": "Reason text",
                                "type": { "kind": "SCALAR", "name": "String", "ofType": null },
                                "defaultValue": "\"Deprecated\""
                            }
                        ]
                    }
                ],
                "types": [
                    {
                        "kind": "OBJECT",
                        "name": "Query",
                        "description": "Root query",
                        "fields": [
                            {
                                "name": "user",
                                "description": "Lookup a user",
                                "args": [
                                    {
                                        "name": "id",
                                        "description": "User ID",
                                        "type": {
                                            "kind": "NON_NULL",
                                            "name": null,
                                            "ofType": { "kind": "SCALAR", "name": "ID", "ofType": null }
                                        },
                                        "defaultValue": null
                                    }
                                ],
                                "type": { "kind": "OBJECT", "name": "User", "ofType": null },
                                "isDeprecated": false,
                                "deprecationReason": null
                            }
                        ],
                        "inputFields": null,
                        "enumValues": null,
                        "possibleTypes": null
                    },
                    {
                        "kind": "OBJECT",
                        "name": "Mutation",
                        "description": "Root mutation",
                        "fields": [
                            {
                                "name": "createUser",
                                "description": null,
                                "args": [],
                                "type": {
                                    "kind": "NON_NULL",
                                    "name": null,
                                    "ofType": { "kind": "OBJECT", "name": "User", "ofType": null }
                                },
                                "isDeprecated": false,
                                "deprecationReason": null
                            }
                        ],
                        "inputFields": null,
                        "enumValues": null,
                        "possibleTypes": null
                    },
                    {
                        "kind": "OBJECT",
                        "name": "User",
                        "description": "A user",
                        "fields": [
                            {
                                "name": "id",
                                "description": null,
                                "args": [],
                                "type": {
                                    "kind": "NON_NULL",
                                    "name": null,
                                    "ofType": { "kind": "SCALAR", "name": "ID", "ofType": null }
                                },
                                "isDeprecated": false,
                                "deprecationReason": null
                            },
                            {
                                "name": "emails",
                                "description": null,
                                "args": [],
                                "type": {
                                    "kind": "NON_NULL",
                                    "name": null,
                                    "ofType": {
                                        "kind": "LIST",
                                        "name": null,
                                        "ofType": {
                                            "kind": "NON_NULL",
                                            "name": null,
                                            "ofType": { "kind": "SCALAR", "name": "String", "ofType": null }
                                        }
                                    }
                                },
                                "isDeprecated": false,
                                "deprecationReason": null
                            }
                        ],
                        "inputFields": null,
                        "enumValues": null,
                        "possibleTypes": null
                    },
                    {
                        "kind": "INPUT_OBJECT",
                        "name": "CreateUserInput",
                        "description": "User input",
                        "fields": null,
                        "inputFields": [
                            {
                                "name": "email",
                                "description": null,
                                "type": { "kind": "SCALAR", "name": "String", "ofType": null },
                                "defaultValue": "\"test@example.com\""
                            }
                        ],
                        "enumValues": null,
                        "possibleTypes": null
                    },
                    {
                        "kind": "ENUM",
                        "name": "Status",
                        "description": null,
                        "fields": null,
                        "inputFields": null,
                        "enumValues": [
                            {
                                "name": "ACTIVE",
                                "description": null,
                                "isDeprecated": false,
                                "deprecationReason": null
                            }
                        ],
                        "possibleTypes": null
                    },
                    {
                        "kind": "SCALAR",
                        "name": "ID",
                        "description": null,
                        "fields": null,
                        "inputFields": null,
                        "enumValues": null,
                        "possibleTypes": null
                    },
                    {
                        "kind": "SCALAR",
                        "name": "String",
                        "description": null,
                        "fields": null,
                        "inputFields": null,
                        "enumValues": null,
                        "possibleTypes": null
                    }
                ]
            }
        });

        let schema = parse_graphql_introspection_value(&introspection).expect("Failed to parse introspection");

        assert_eq!(schema.description, Some("Test schema".to_string()));
        assert_eq!(schema.queries.len(), 1);
        assert_eq!(schema.queries[0].name, "user");
        assert_eq!(schema.mutations.len(), 1);
        assert!(schema.types.contains_key("User"));
        assert!(schema.types.contains_key("CreateUserInput"));
        assert!(schema.types.contains_key("Status"));
        assert_eq!(schema.directives.len(), 1);

        let user = &schema.types["User"];
        assert_eq!(user.fields[1].name, "emails");
        assert!(user.fields[1].is_list);
        assert!(!user.fields[1].list_item_nullable);
        assert!(!user.fields[1].is_nullable);

        let input = &schema.types["CreateUserInput"];
        assert_eq!(
            input.input_fields[0].default_value,
            Some("\"test@example.com\"".to_string())
        );
    }

    #[test]
    fn test_parse_graphql_schema_from_introspection_json_file() {
        let dir = tempdir().expect("temp dir");
        let path = dir.path().join("schema.json");
        let introspection = json!({
            "data": {
                "__schema": {
                    "description": null,
                    "queryType": { "name": "Query" },
                    "mutationType": null,
                    "subscriptionType": null,
                    "directives": [],
                    "types": [
                        {
                            "kind": "OBJECT",
                            "name": "Query",
                            "description": null,
                            "fields": [
                                {
                                    "name": "hello",
                                    "description": null,
                                    "args": [],
                                    "type": {
                                        "kind": "NON_NULL",
                                        "name": null,
                                        "ofType": { "kind": "SCALAR", "name": "String", "ofType": null }
                                    },
                                    "isDeprecated": false,
                                    "deprecationReason": null
                                }
                            ],
                            "inputFields": null,
                            "enumValues": null,
                            "possibleTypes": null
                        },
                        {
                            "kind": "SCALAR",
                            "name": "String",
                            "description": null,
                            "fields": null,
                            "inputFields": null,
                            "enumValues": null,
                            "possibleTypes": null
                        }
                    ]
                }
            }
        });

        fs::write(&path, introspection.to_string()).expect("write introspection file");
        let schema = parse_graphql_schema(&path).expect("parse introspection file");

        assert_eq!(schema.queries.len(), 1);
        assert_eq!(schema.queries[0].name, "hello");
    }

    #[test]
    fn type_extensions_are_merged_into_their_types() {
        let schema = parse_graphql_sdl_string(
            r#"
            extend type Query { user(id: ID!): User }
            type Query { hello: String! }
            interface Named { name: String! }
            interface Node { id: ID! }
            type User implements Node { id: ID! }
            extend type User implements Named { name: String! }
            extend interface Node { version: Int }
            enum Role { ADMIN }
            extend enum Role { GUEST }
            input Filter { limit: Int }
            extend input Filter { offset: Int }
            type Post { id: ID! }
            union Result = User
            extend union Result = Post
            scalar Date
            extend scalar Date @specifiedBy(url: "https://example.com/date")
        "#,
        )
        .expect("the extensions are valid");

        let names = |fields: &[GraphQLField]| fields.iter().map(|field| field.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&schema.queries), ["hello", "user"]);
        assert_eq!(names(&schema.types["User"].fields), ["id", "name"]);
        assert_eq!(schema.types["User"].interfaces, ["Node", "Named"]);
        assert_eq!(schema.types["Named"].possible_types, ["User"]);
        assert_eq!(names(&schema.types["Node"].fields), ["id", "version"]);
        let roles: Vec<_> = schema.types["Role"]
            .enum_values
            .iter()
            .map(|value| &value.name)
            .collect();
        assert_eq!(roles, ["ADMIN", "GUEST"]);
        let filters: Vec<_> = schema.types["Filter"]
            .input_fields
            .iter()
            .map(|field| &field.name)
            .collect();
        assert_eq!(filters, ["limit", "offset"]);
        assert_eq!(schema.types["Result"].possible_types, ["User", "Post"]);
    }

    #[test]
    fn a_type_extension_that_does_not_fit_is_an_error() {
        for (extension, message) in [
            (
                "extend type Missing { id: ID! }",
                "'Missing', which the schema does not define",
            ),
            ("extend interface User { name: String }", "'User' has another kind"),
            ("extend type User { id: ID! }", "'User' repeats 'id'"),
        ] {
            let sdl = format!("type Query {{ user: User }} type User {{ id: ID! }} {extension}");
            let error = parse_graphql_sdl_string(&sdl).expect_err(extension).to_string();
            assert!(error.contains(message), "{extension}: {error}");
        }
    }

    #[test]
    fn the_schema_definition_names_the_root_types() {
        let schema = parse_graphql_sdl_string(
            r"
            schema { query: RootQuery mutation: Changes }
            interface Entry { self: RootQuery }
            type RootQuery implements Entry { self: RootQuery health: String! }
            type Changes { reset: Payload! }
            type Payload { query: RootQuery }
            type Subscription { plan: String }
        ",
        )
        .expect("the root types are defined");

        assert_eq!(schema.queries.len(), 2);
        assert_eq!(schema.queries[0].type_name, "Query");
        assert_eq!(schema.mutations[0].name, "reset");
        assert!(schema.subscriptions.is_empty(), "Subscription is a plain type here");
        assert_eq!(schema.types["Payload"].fields[0].type_name, "Query");
        assert_eq!(schema.types["Entry"].possible_types, ["Query"]);
        let names: Vec<_> = schema.types.keys().map(String::as_str).collect();
        assert_eq!(names, ["Entry", "Payload", "Subscription"]);
    }

    #[test]
    fn a_schema_definition_that_does_not_fit_is_an_error() {
        for (sdl, message) in [
            (
                "schema { query: Missing } type Query { id: ID }",
                "query root type 'Missing'",
            ),
            (
                "schema { query: Root } type Root { id: ID } type Query { id: ID }",
                "another type with that name",
            ),
            (
                "schema { query: Query } schema { query: Query } type Query { id: ID }",
                "Duplicate schema definition",
            ),
            (
                "schema { mutation: Root } type Root { id: Other } type Other { id: ID }",
                "Query type is required",
            ),
        ] {
            let error = parse_graphql_sdl_string(sdl).expect_err(sdl).to_string();
            assert!(error.contains(message), "{sdl}: {error}");
        }
    }

    #[test]
    fn a_second_query_type_is_an_error() {
        let error = parse_graphql_sdl_string("type Query { a: Int } type Query { b: Int }")
            .expect_err("Query is defined twice")
            .to_string();
        assert!(error.contains("Duplicate type definition: 'Query'"), "{error}");
    }

    #[test]
    fn an_undefined_interface_is_an_error() {
        let error = parse_graphql_sdl_string("type Query { user: User } type User implements Node { id: ID! }")
            .expect_err("Node is not defined")
            .to_string();
        assert!(error.contains("'User' implements 'Node'"), "{error}");
    }

    #[test]
    fn directive_locations_have_their_graphql_names() {
        let schema = parse_graphql_sdl_string(
            "directive @auth on FIELD_DEFINITION | OBJECT | INPUT_FIELD_DEFINITION type Query { id: ID }",
        )
        .expect("the directive is valid");
        assert_eq!(
            schema.directives[0].locations,
            ["FIELD_DEFINITION", "OBJECT", "INPUT_FIELD_DEFINITION"]
        );
    }

    #[test]
    fn a_list_of_lists_is_an_error() {
        for (sdl, place) in [
            ("type Query { matrix: [[Int!]!]! }", "'Query.matrix': '[[Int!]!]!'"),
            (
                "type Query { sum(rows: [[Int]]): Int }",
                "'Query.sum(rows:)': '[[Int]]'",
            ),
            (
                "type Query { id: ID } input Grid { rows: [[Int]] }",
                "'Grid.rows': '[[Int]]'",
            ),
        ] {
            let error = parse_graphql_sdl_string(sdl).expect_err(sdl).to_string();
            assert!(error.contains(place), "{sdl}: {error}");
        }
    }

    /// An introspection document with a custom root type and an interface.
    fn introspection_with_interface(matrix: &Value) -> Value {
        let string = json!({ "kind": "SCALAR", "name": "String" });
        json!({
            "__schema": {
                "queryType": { "name": "Root" },
                "types": [
                    {
                        "kind": "OBJECT",
                        "name": "Root",
                        "fields": [
                            { "name": "node", "args": [], "type": { "kind": "INTERFACE", "name": "Node" } },
                            { "name": "matrix", "args": [], "type": matrix }
                        ]
                    },
                    {
                        "kind": "INTERFACE",
                        "name": "Node",
                        "interfaces": [],
                        "fields": [
                            { "name": "root", "args": [], "type": { "kind": "OBJECT", "name": "Root" } }
                        ]
                    },
                    {
                        "kind": "OBJECT",
                        "name": "User",
                        "interfaces": [{ "name": "Node" }],
                        "fields": [{ "name": "name", "args": [], "type": string }]
                    }
                ],
                "directives": []
            }
        })
    }

    #[test]
    fn introspection_json_keeps_interfaces_and_custom_root_types() {
        let list = json!({ "kind": "LIST", "ofType": { "kind": "SCALAR", "name": "Int" } });
        let schema = parse_graphql_introspection_value(&introspection_with_interface(&list)).expect("valid schema");
        assert_eq!(schema.queries.len(), 2);
        assert_eq!(schema.types["User"].interfaces, ["Node"]);
        assert_eq!(schema.types["Node"].possible_types, ["User"]);
        assert_eq!(schema.types["Node"].fields[0].type_name, "Query");
    }

    #[test]
    fn a_list_of_lists_in_introspection_json_is_an_error() {
        let list = json!({ "kind": "LIST", "ofType": { "kind": "SCALAR", "name": "Int" } });
        let nested = json!({ "kind": "LIST", "ofType": { "kind": "NON_NULL", "ofType": list } });
        let error = parse_graphql_introspection_value(&introspection_with_interface(&nested))
            .expect_err("a list of lists")
            .to_string();
        assert!(error.contains("a list of lists"), "{error}");
    }
}
