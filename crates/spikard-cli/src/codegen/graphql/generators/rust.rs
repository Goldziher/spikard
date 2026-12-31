//! Rust GraphQL code generation using async-graphql macros.
//!
//! The generator is a preview. Its resolvers answer with a GraphQL error until the user implements
//! them.

use super::GraphQLGenerator;
use super::base::type_identifier;
use super::rust_default::InputValue;
use super::rust_layout::Layout;
use crate::codegen::graphql::spec_parser::{GraphQLArgument, GraphQLField, GraphQLSchema, GraphQLType, TypeKind};
use anyhow::Result;
use spikard_codegen::escape::{IdentifierKind, Language, rust};
use std::collections::BTreeSet;

/// The stubs do not read their arguments, and the schema decides how many there are.
const ALLOW_IN_STUBS: &str =
    "#[allow(unused_variables, clippy::too_many_arguments, reason = \"the schema gives the arguments\")]\n";

/// The schema decides the names and the sizes of the members.
const ALLOW_IN_MEMBERS: &str =
    "#[allow(clippy::large_enum_variant, non_camel_case_types, reason = \"the schema gives the members\")]\n";

/// The error of a resolver that the user has not written.
fn not_implemented(operation: &str, field: &str) -> String {
    let message = rust::string_literal(&format!("not implemented: {operation} `{field}`"));
    format!("async_graphql::Error::new({message})")
}

/// Rust GraphQL code generator
///
/// Generates Rust code with async-graphql macro-based implementations.
/// Supports Object types, Input types, Enums, Scalars, Unions, and Interfaces.
#[derive(Debug, Clone)]
pub struct RustGenerator {
    /// Include serde derives for serialization/deserialization
    include_serde: bool,
    /// Include Debug derives
    include_debug: bool,
}

impl RustGenerator {
    /// Create a new Rust GraphQL generator with default settings
    #[must_use]
    pub const fn new() -> Self {
        Self {
            include_serde: true,
            include_debug: true,
        }
    }

    /// Builder method to disable serde derives
    #[allow(dead_code)]
    #[must_use]
    pub const fn without_serde(mut self) -> Self {
        self.include_serde = false;
        self
    }

    /// Builder method to disable debug derives
    #[allow(dead_code)]
    #[must_use]
    pub const fn without_debug(mut self) -> Self {
        self.include_debug = false;
        self
    }

    /// Map GraphQL scalar type to Rust type annotation
    fn map_scalar_type(&self, gql_type: &str) -> String {
        match gql_type {
            "String" => "String".to_string(),
            "Int" => "i32".to_string(),
            "Float" => "f64".to_string(),
            "Boolean" => "bool".to_string(),
            "ID" => "async_graphql::ID".to_string(),
            custom => type_identifier(Language::Rust, custom),
        }
    }

    /// Map GraphQL type to Rust type with proper nullability and list handling
    fn map_type(&self, type_name: &str, is_nullable: bool, is_list: bool, list_item_nullable: bool) -> String {
        wrap_type(
            self.map_scalar_type(type_name),
            is_nullable,
            is_list,
            list_item_nullable,
        )
    }

    /// The Rust type of a field of the object or interface type `owner`.
    fn map_field_type(&self, layout: &Layout, owner: &str, field: &GraphQLField) -> String {
        let mut base = self.map_scalar_type(&field.type_name);
        if layout.is_boxed(owner, &field.name) {
            base = format!("Box<{base}>");
        }
        wrap_type(base, field.is_nullable, field.is_list, field.list_item_nullable)
    }

    fn map_argument_type(&self, argument: &GraphQLArgument) -> String {
        self.map_type(
            &argument.type_name,
            argument.is_nullable,
            argument.is_list,
            argument.list_item_nullable,
        )
    }

    /// Generate documentation from description
    fn gen_doc(&self, description: Option<&str>, indent: usize) -> String {
        description.map_or_else(String::new, |description| {
            format!("{}{}\n", " ".repeat(indent), rust::docstring(description, indent))
        })
    }

    /// The attributes of the generated type for `name`. `own` are the derives before the optional ones,
    /// and `last` is the one of async-graphql.
    fn gen_derives(&self, name: &str, own: &[&str], last: Option<&str>) -> String {
        let mut derives = own.to_vec();
        if self.include_debug {
            derives.push("Debug");
        }
        if self.include_serde {
            derives.push("serde::Serialize");
            derives.push("serde::Deserialize");
        }
        derives.extend(last);
        let has_rust_case = name.starts_with(char::is_uppercase) && !name.contains('_');
        let allow = if has_rust_case {
            ""
        } else {
            "#[allow(non_camel_case_types, reason = \"the schema gives the name\")]\n"
        };
        format!("{allow}#[derive({})]\n", derives.join(", "))
    }

    /// The declaration of a type with its name in the schema, because async-graphql would change
    /// `HTTPError` to `HttpError`. `options` are further options of async-graphql.
    fn gen_declaration(&self, keyword: &str, name: &str, options: &str) -> String {
        format!(
            "#[graphql(name = {}{options})]\npub {keyword} {} {{\n",
            rust::string_literal(name),
            type_identifier(Language::Rust, name)
        )
    }

    /// The variants of a union or an interface, one for each member.
    fn gen_member_variants(&self, possible_types: &[String]) -> String {
        possible_types
            .iter()
            .map(|name| type_identifier(Language::Rust, name))
            .map(|member| format!("    {member}({member}),\n"))
            .collect()
    }

    /// Generate Object type definition
    ///
    /// A field with arguments becomes a resolver method, because a struct field cannot take any.
    fn gen_object_type(&self, type_def: &GraphQLType, layout: &Layout) -> String {
        let (stored, computed): (Vec<_>, Vec<_>) = type_def.fields.iter().partition(|field| field.arguments.is_empty());
        let identifier = type_identifier(Language::Rust, &type_def.name);
        let doc = self.gen_doc(type_def.description.as_deref(), 0);
        let mut code = doc.clone();
        if stored.is_empty() {
            code.push_str(&self.gen_derives(&type_def.name, &["Clone", "Default"], None));
            code.push_str(&format!("pub struct {identifier} {{}}\n\n{doc}{ALLOW_IN_STUBS}"));
            code.push_str(&format!(
                "#[async_graphql::Object(name = {})]\n",
                rust::string_literal(&type_def.name)
            ));
        } else {
            code.push_str(&self.gen_derives(&type_def.name, &["Clone"], Some("async_graphql::SimpleObject")));
            let options = if computed.is_empty() { "" } else { ", complex" };
            code.push_str(&self.gen_declaration("struct", &type_def.name, options));
            for field in stored {
                // The enum of an interface converts what it reads from this type, so it needs the value.
                let options = if layout.is_interface_field(&type_def.name, &field.name) {
                    ", owned"
                } else {
                    ""
                };
                code.push_str(&self.gen_doc(field.description.as_deref(), 4));
                code.push_str(&format!(
                    "    #[graphql(name = {}{}{options})]\n    pub {}: {},\n",
                    rust::string_literal(&field.name),
                    gen_deprecation(field.deprecation_reason.as_deref()),
                    rust::identifier(&field.name, IdentifierKind::Variable),
                    self.map_field_type(layout, &type_def.name, field)
                ));
            }
            code.push_str("}\n");
            if computed.is_empty() {
                return code;
            }
            code.push_str(&format!("\n{ALLOW_IN_STUBS}#[async_graphql::ComplexObject]\n"));
        }

        code.push_str(&format!("impl {identifier} {{\n"));
        for field in computed {
            code.push_str(&self.gen_resolver(layout, &type_def.name, "field", field));
        }
        code.push_str("}\n");
        code
    }

    /// The attribute, the name and the arguments of a resolver method.
    fn gen_resolver_signature(&self, schema: &GraphQLSchema, field: &GraphQLField) -> String {
        let mut code = self.gen_doc(field.description.as_deref(), 4);
        for argument in &field.arguments {
            code.push_str(&InputValue::from(argument).gen_lost_default(schema, 4));
        }
        code.push_str(&format!(
            "    #[graphql(name = {}{})]\n    pub async fn {}(&self",
            rust::string_literal(&field.name),
            gen_deprecation(field.deprecation_reason.as_deref()),
            rust::identifier(&field.name, IdentifierKind::Function)
        ));
        for argument in &field.arguments {
            code.push_str(&format!(
                ", #[graphql(name = {}{}{})] {}: {}",
                rust::string_literal(&argument.name),
                gen_description(argument.description.as_deref()),
                InputValue::from(argument).gen_default(schema),
                rust::identifier(&argument.name, IdentifierKind::Variable),
                self.map_argument_type(argument)
            ));
        }
        code.push(')');
        code
    }

    /// Generate a resolver method that answers with an error
    fn gen_resolver(&self, layout: &Layout, owner: &str, operation: &str, field: &GraphQLField) -> String {
        let place = if operation == "field" {
            format!("{owner}.{}", field.name)
        } else {
            field.name.clone()
        };
        format!(
            "{} -> async_graphql::Result<{}> {{\n        Err({})\n    }}\n",
            self.gen_resolver_signature(layout.schema, field),
            self.map_field_type(layout, owner, field),
            not_implemented(operation, &place)
        )
    }

    /// Generate `InputObject` type definition
    fn gen_input_object_type(&self, type_def: &GraphQLType, layout: &Layout) -> String {
        let mut code = self.gen_doc(type_def.description.as_deref(), 0);
        code.push_str(&self.gen_derives(&type_def.name, &["Clone"], Some("async_graphql::InputObject")));
        code.push_str(&self.gen_declaration("struct", &type_def.name, ""));

        for field in &type_def.input_fields {
            let mut base = self.map_scalar_type(&field.type_name);
            if layout.is_boxed(&type_def.name, &field.name) {
                base = format!("Box<{base}>");
            }
            let input = InputValue::from(field);
            code.push_str(&self.gen_doc(field.description.as_deref(), 4));
            code.push_str(&input.gen_lost_default(layout.schema, 4));
            code.push_str(&format!(
                "    #[graphql(name = {}{})]\n    pub {}: {},\n",
                rust::string_literal(&field.name),
                input.gen_default(layout.schema),
                rust::identifier(&field.name, IdentifierKind::Variable),
                wrap_type(base, field.is_nullable, field.is_list, field.list_item_nullable)
            ));
        }

        code.push_str("}\n");
        code
    }

    /// Generate Enum type definition
    fn gen_enum_type(&self, type_def: &GraphQLType) -> String {
        let mut code = self.gen_doc(type_def.description.as_deref(), 0);
        code.push_str(&self.gen_derives(
            &type_def.name,
            &["Clone", "Copy", "PartialEq", "Eq"],
            Some("async_graphql::Enum"),
        ));
        code.push_str(&self.gen_declaration("enum", &type_def.name, ""));

        for value in &type_def.enum_values {
            let variant_name = rust::identifier(&value.name, IdentifierKind::Variant);
            code.push_str(&self.gen_doc(value.description.as_deref(), 4));
            code.push_str(&format!(
                "    #[graphql(name = \"{}\"{})]\n",
                value.name,
                gen_deprecation(value.deprecation_reason.as_deref())
            ));
            if self.include_serde {
                code.push_str(&format!("    #[serde(rename = \"{}\")]\n", value.name));
            }
            code.push_str(&format!("    {variant_name},\n"));
        }

        code.push_str("}\n");
        code
    }

    /// Generate a scalar type
    ///
    /// A type alias would have the GraphQL name of its target. The type holds any value, because the
    /// schema does not say what a value of the scalar looks like.
    fn gen_scalar_type(&self, type_def: &GraphQLType) -> String {
        let summary = format!(
            "Custom scalar type: {}",
            type_def.description.as_deref().unwrap_or(&type_def.name)
        );
        let identifier = type_identifier(Language::Rust, &type_def.name);
        format!(
            "{}\n{}pub struct {identifier}(pub async_graphql::Value);\n\n\
             {}#[async_graphql::Scalar(name = {})]\n\
             impl async_graphql::ScalarType for {identifier} {{\n    \
             fn parse(value: async_graphql::Value) -> async_graphql::InputValueResult<Self> {{\n        \
             Ok(Self(value))\n    \
             }}\n\n    \
             fn to_value(&self) -> async_graphql::Value {{\n        \
             self.0.clone()\n    \
             }}\n\
             }}\n",
            rust::docstring(&summary, 0),
            self.gen_derives(&type_def.name, &["Clone"], None),
            self.gen_doc(type_def.description.as_deref(), 0),
            rust::string_literal(&type_def.name)
        )
    }

    /// Generate Union type enum
    fn gen_union_type(&self, type_def: &GraphQLType) -> String {
        let mut code = self.gen_doc(type_def.description.as_deref(), 0);
        code.push_str(ALLOW_IN_MEMBERS);
        code.push_str(&self.gen_derives(&type_def.name, &["Clone"], Some("async_graphql::Union")));
        code.push_str(&self.gen_declaration("enum", &type_def.name, ""));
        code.push_str(&self.gen_member_variants(&type_def.possible_types));
        code.push_str("}\n");
        code
    }

    /// Generate the enum of an interface, with a variant for each object type that implements it
    fn gen_interface_type(&self, type_def: &GraphQLType, layout: &Layout) -> Result<String> {
        let mut code = String::new();
        if type_def.possible_types.is_empty() {
            if let Some(description) = &type_def.description {
                code.push_str(&format!("{}\n", rust::comment(description, 0)));
            }
            code.push_str(&format!(
                "// Interface {} has no discovered implementors in the parsed schema.\n",
                type_def.name
            ));
            return Ok(code);
        }

        for interface in &type_def.interfaces {
            code.push_str(&format!(
                "// The schema of async-graphql does not state that {} implements {interface}.\n",
                type_def.name
            ));
        }
        code.push_str(&self.gen_doc(type_def.description.as_deref(), 0));
        code.push_str(ALLOW_IN_MEMBERS);
        code.push_str(&self.gen_derives(&type_def.name, &["Clone"], Some("async_graphql::Interface")));

        for field in &type_def.fields {
            let identifier = rust::identifier(&field.name, IdentifierKind::Function).to_string();
            for argument in &field.arguments {
                code.push_str(&InputValue::from(argument).gen_lost_default(layout.schema, 0));
            }
            code.push_str(&format!(
                "#[graphql(field(name = {}, method = \"{}\", ty = \"{}\"{}{}",
                rust::string_literal(&field.name),
                identifier.strip_prefix("r#").unwrap_or(&identifier),
                self.map_field_type(layout, &type_def.name, field),
                gen_description(field.description.as_deref()),
                gen_deprecation(field.deprecation_reason.as_deref())
            ));
            for argument in &field.arguments {
                code.push_str(&format!(
                    ", arg(name = {}, ty = \"{}\"{}{})",
                    rust::string_literal(&argument.name),
                    self.map_argument_type(argument),
                    gen_description(argument.description.as_deref()),
                    InputValue::from(argument).gen_default(layout.schema)
                ));
            }
            code.push_str("))]\n");
        }

        let options = layout.interface_options(type_def)?;
        code.push_str(&self.gen_declaration("enum", &type_def.name, options));
        code.push_str(&self.gen_member_variants(&type_def.possible_types));
        code.push_str("}\n");
        Ok(code)
    }

    /// Generate type definition code
    fn gen_type_definition(&self, type_def: &GraphQLType, layout: &Layout) -> Result<String> {
        Ok(match type_def.kind {
            TypeKind::Object => self.gen_object_type(type_def, layout),
            TypeKind::InputObject => self.gen_input_object_type(type_def, layout),
            TypeKind::Enum => self.gen_enum_type(type_def),
            TypeKind::Scalar => self.gen_scalar_type(type_def),
            TypeKind::Union => self.gen_union_type(type_def),
            TypeKind::Interface => self.gen_interface_type(type_def, layout)?,
            _ => String::new(),
        })
    }

    fn gen_types_body(&self, layout: &Layout) -> Result<String> {
        let mut code = String::new();
        for type_def in layout.declared_types() {
            code.push_str(&self.gen_type_definition(type_def, layout)?);
            code.push('\n');
        }
        Ok(code)
    }

    /// The struct of a root type. Another type can have it as a field or a member, so it has the same
    /// derives as the other types.
    fn gen_root_struct(&self, name: &str) -> String {
        format!(
            "/// {name} root type resolver\n{}pub struct {name} {{}}\n\n",
            self.gen_derives(name, &["Clone", "Default"], None)
        )
    }

    fn gen_root_object(&self, layout: &Layout, name: &str, operation: &str, fields: &[GraphQLField]) -> String {
        let mut code = self.gen_root_struct(name);
        code.push_str(&format!("{ALLOW_IN_STUBS}#[async_graphql::Object]\nimpl {name} {{\n"));
        for field in fields {
            code.push_str(&self.gen_resolver(layout, name, operation, field));
        }
        code.push_str("}\n\n");
        code
    }

    fn gen_resolvers_body(&self, schema: &GraphQLSchema, layout: &Layout) -> String {
        let mut code = self.gen_root_object(layout, "Query", "query", &schema.queries);

        if !schema.mutations.is_empty() {
            code.push_str(&self.gen_root_object(layout, "Mutation", "mutation", &schema.mutations));
        }

        if !schema.subscriptions.is_empty() {
            code.push_str(&self.gen_root_struct("Subscription"));
            code.push_str(&format!(
                "{ALLOW_IN_STUBS}#[async_graphql::Subscription]\nimpl Subscription {{\n"
            ));
            for field in &schema.subscriptions {
                let item_type = self.map_field_type(layout, "Subscription", field);
                code.push_str(&self.gen_resolver_signature(schema, field));
                code.push_str(&format!(
                    " -> async_graphql::Result<impl futures_util::stream::Stream<Item = {item_type}>> {{\n"
                ));
                // `impl Stream` needs a concrete type, which the error alone does not give.
                code.push_str(&format!(
                    "        Err::<futures_util::stream::Empty<{item_type}>, _>({})\n    }}\n",
                    not_implemented("subscription", &field.name)
                ));
            }
            code.push_str("}\n\n");
        }

        code
    }

    fn gen_schema_body(&self, schema: &GraphQLSchema, layout: &Layout) -> String {
        let mut code = String::new();
        let (mutation_root, mutation_value) = if schema.mutations.is_empty() {
            ("async_graphql::EmptyMutation", "async_graphql::EmptyMutation")
        } else {
            ("Mutation", "Mutation::default()")
        };
        let (subscription_root, subscription_value) = if schema.subscriptions.is_empty() {
            ("async_graphql::EmptySubscription", "async_graphql::EmptySubscription")
        } else {
            ("Subscription", "Subscription::default()")
        };

        code.push_str("/// Build the complete GraphQL schema\n");
        code.push_str("///\n");
        code.push_str("/// Constructs the async-graphql schema with generated root resolvers.\n");
        code.push_str("/// The schema is type-safe and fully introspectable.\n");
        code.push_str(&format!(
            "pub fn build_schema() -> async_graphql::Schema<Query, {mutation_root}, {subscription_root}> {{\n"
        ));
        code.push_str(&format!(
            "    async_graphql::Schema::build(Query::default(), {mutation_value}, {subscription_value})\n"
        ));
        // async-graphql finds only the types that a root type refers to.
        for type_def in layout.declared_types().filter(|definition| has_rust_type(definition)) {
            let direction = if type_def.kind == TypeKind::InputObject {
                "input"
            } else {
                "output"
            };
            code.push_str(&format!(
                "        .register_{direction}_type::<{}>()\n",
                type_identifier(Language::Rust, &type_def.name)
            ));
        }
        code.push_str("        .finish()\n");
        code.push_str("}\n\n");

        code.push_str("#[cfg(test)]\n");
        code.push_str("mod tests {\n");
        code.push_str("    use super::*;\n\n");
        code.push_str("    #[tokio::test]\n");
        code.push_str("    async fn test_schema_builds_successfully() {\n");
        code.push_str("        let _schema = build_schema();\n");
        code.push_str("    }\n");
        code.push_str("}\n");

        code
    }
}

fn wrap_type(base: String, is_nullable: bool, is_list: bool, list_item_nullable: bool) -> String {
    let with_list = match (is_list, list_item_nullable) {
        (true, true) => format!("Vec<Option<{base}>>"),
        (true, false) => format!("Vec<{base}>"),
        (false, _) => base,
    };
    if is_nullable {
        format!("Option<{with_list}>")
    } else {
        with_list
    }
}

/// The deprecation option of a `graphql` attribute, with a comma before it.
fn gen_deprecation(reason: Option<&str>) -> String {
    reason.map_or_else(String::new, |reason| {
        format!(", deprecation = {}", rust::string_literal(reason))
    })
}

/// The description option of an argument or an interface field, with a comma before it.
fn gen_description(description: Option<&str>) -> String {
    description.map_or_else(String::new, |description| {
        format!(", desc = {}", rust::string_literal(description))
    })
}

/// Whether the generated code declares a type for `definition`.
const fn has_rust_type(definition: &GraphQLType) -> bool {
    match definition.kind {
        TypeKind::Object | TypeKind::InputObject | TypeKind::Enum | TypeKind::Scalar | TypeKind::Union => true,
        TypeKind::Interface => !definition.possible_types.is_empty(),
        _ => false,
    }
}

/// The import of `names` from the sibling module `module`, for an output that is only a part of the
/// code.
fn gen_import(module: &str, names: &BTreeSet<String>) -> String {
    if names.is_empty() {
        return String::new();
    }
    let list = names.iter().map(String::as_str).collect::<Vec<_>>().join(", ");
    let list = if names.len() == 1 { list } else { format!("{{{list}}}") };
    format!(
        "// Write the `{module}` output to the module `{module}` next to this one.\nuse super::{module}::{list};\n\n"
    )
}

/// The Rust names of the types in the schema that the fields in `fields` use.
fn used_types<'a>(schema: &GraphQLSchema, fields: impl Iterator<Item = &'a GraphQLField>) -> BTreeSet<String> {
    fields
        .flat_map(|field| std::iter::once(&field.type_name).chain(field.arguments.iter().map(|a| &a.type_name)))
        .filter(|name| schema.types.contains_key(*name) && !Layout::is_built_in(name))
        .map(|name| type_identifier(Language::Rust, name))
        .collect()
}

/// The root types that the types of the schema use.
fn used_root_types(schema: &GraphQLSchema) -> BTreeSet<String> {
    let used: BTreeSet<&String> = schema
        .types
        .values()
        .flat_map(|definition| {
            let fields = definition.fields.iter().map(|field| &field.type_name);
            fields.chain(&definition.possible_types)
        })
        .collect();
    ["Query", "Mutation"]
        .into_iter()
        .map(str::to_string)
        .filter(|name| used.contains(name) && !schema.types.contains_key(name))
        .collect()
}

impl Default for RustGenerator {
    fn default() -> Self {
        Self::new()
    }
}

impl GraphQLGenerator for RustGenerator {
    fn generate_types(&self, schema: &GraphQLSchema) -> Result<String> {
        let layout = Layout::new(schema)?;
        let mut code = String::new();

        code.push_str("// GraphQL type definitions\n");
        code.push_str("// Auto-generated by Spikard CLI with async-graphql macros\n");
        code.push_str("// Rust 2024 edition\n\n");
        code.push_str(&gen_import("resolvers", &used_root_types(schema)));
        code.push_str(&self.gen_types_body(&layout)?);

        Ok(code)
    }

    fn generate_resolvers(&self, schema: &GraphQLSchema) -> Result<String> {
        let layout = Layout::new(schema)?;
        let mut code = String::new();

        code.push_str("// GraphQL resolvers (Query, Mutation, Subscription)\n");
        code.push_str("// Auto-generated by Spikard CLI\n\n");
        let fields = schema
            .queries
            .iter()
            .chain(&schema.mutations)
            .chain(&schema.subscriptions);
        code.push_str(&gen_import("types", &used_types(schema, fields)));
        code.push_str(&self.gen_resolvers_body(schema, &layout));

        Ok(code)
    }

    fn generate_schema_definition(&self, schema: &GraphQLSchema) -> Result<String> {
        let layout = Layout::new(schema)?;
        let mut code = String::new();

        code.push_str("// GraphQL schema builder\n");
        code.push_str("// Auto-generated by Spikard CLI\n\n");
        let types = layout
            .declared_types()
            .filter(|definition| has_rust_type(definition))
            .map(|definition| type_identifier(Language::Rust, &definition.name))
            .collect();
        let roots = [
            ("Query", true),
            ("Mutation", !schema.mutations.is_empty()),
            ("Subscription", !schema.subscriptions.is_empty()),
        ]
        .into_iter()
        .filter(|(_, exists)| *exists)
        .map(|(name, _)| name.to_string())
        .collect();
        code.push_str(&gen_import("types", &types));
        code.push_str(&gen_import("resolvers", &roots));
        code.push_str(&self.gen_schema_body(schema, &layout));

        Ok(code)
    }

    fn generate_complete(&self, schema: &GraphQLSchema) -> Result<String> {
        let layout = Layout::new(schema)?;
        let mut code = String::new();

        code.push_str("// GraphQL schema implementation\n");
        code.push_str("// Auto-generated by Spikard CLI with async-graphql\n");
        code.push_str("// Rust 2024 edition, ready for integration into a Spikard app\n\n");
        code.push_str(&self.gen_types_body(&layout)?);
        code.push('\n');
        code.push_str(&self.gen_resolvers_body(schema, &layout));
        code.push_str(&self.gen_schema_body(schema, &layout));

        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::graphql::spec_parser::parse_graphql_sdl_string;

    #[test]
    fn test_map_scalar_types() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_scalar_type("String"), "String");
        assert_eq!(generator.map_scalar_type("Int"), "i32");
        assert_eq!(generator.map_scalar_type("Float"), "f64");
        assert_eq!(generator.map_scalar_type("Boolean"), "bool");
        assert_eq!(generator.map_scalar_type("ID"), "async_graphql::ID");
    }

    #[test]
    fn test_map_type_non_nullable() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", false, false, true), "String");
    }

    #[test]
    fn test_map_type_nullable() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", true, false, true), "Option<String>");
    }

    #[test]
    fn test_map_type_list() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", false, true, true), "Vec<Option<String>>");
    }

    #[test]
    fn test_map_type_nullable_list() {
        let generator = RustGenerator::new();
        assert_eq!(
            generator.map_type("String", true, true, true),
            "Option<Vec<Option<String>>>"
        );
    }

    #[test]
    fn test_map_type_with_list_item_nullability_nullable_items() {
        let generator = RustGenerator::new();
        assert_eq!(
            generator.map_type("String", true, true, true),
            "Option<Vec<Option<String>>>"
        );
    }

    #[test]
    fn test_map_type_with_list_item_nullability_non_nullable_items() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", true, true, false), "Option<Vec<String>>");
    }

    #[test]
    fn test_map_type_with_list_item_nullability_non_null_list_nullable_items() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", false, true, true), "Vec<Option<String>>");
    }

    #[test]
    fn test_map_type_with_list_item_nullability_non_null_list_non_null_items() {
        let generator = RustGenerator::new();
        assert_eq!(generator.map_type("String", false, true, false), "Vec<String>");
    }

    #[test]
    fn test_generator_has_default() {
        let _ = RustGenerator::default();
        let _ = RustGenerator::new();
    }

    #[test]
    fn test_generator_builder_methods() {
        let generator = RustGenerator::new().without_serde().without_debug();
        assert!(!generator.include_serde);
        assert!(!generator.include_debug);
    }

    fn complete(sdl: &str) -> String {
        let schema = parse_graphql_sdl_string(sdl).expect("the schema is valid");
        RustGenerator::new()
            .generate_complete(&schema)
            .expect("the schema is supported")
    }

    fn assert_contains(code: &str, expected: &[&str]) {
        for text in expected {
            assert!(code.contains(text), "{text:?} is missing:\n{code}");
        }
    }

    #[test]
    fn list_items_keep_their_nullability() {
        let code = complete(
            "type Query { find(ids: [ID!]!, names: [String]): [User!]! } type User { tags: [String!]! notes: [String] } \
             input Filter { roles: [Int!] } type Subscription { batches: [User!] }",
        );
        assert_contains(
            &code,
            &[
                "ids: Vec<async_graphql::ID>",
                "names: Option<Vec<Option<String>>>",
                "async_graphql::Result<Vec<User>>",
                "pub tags: Vec<String>,",
                "pub notes: Option<Vec<Option<String>>>,",
                "pub roles: Option<Vec<i32>>,",
                "Stream<Item = Option<Vec<User>>>",
            ],
        );
    }

    #[test]
    fn names_that_rust_cannot_tell_apart_are_an_error() {
        for sdl in [
            "type Query { user: User } type User { userName: String, user_name: String }",
            "type Query { user: User } type User { userName(id: ID): String, user_name: String }",
            "input Filter { userName: String, user_name: String } type Query { users(filter: Filter): String }",
            "type Query { users(userName: String, user_name: String): String }",
        ] {
            let schema = parse_graphql_sdl_string(sdl).unwrap();
            let error = RustGenerator::new().generate_complete(&schema).unwrap_err().to_string();
            assert!(error.contains("'userName' and 'user_name'"), "{sdl}: {error}");
        }
    }

    #[test]
    fn an_interface_without_object_types_has_no_names_that_collide() {
        let code = complete("interface Unused { userName: String, user_name: String } type Query { hello: String }");
        assert_contains(&code, &["// Interface Unused has no discovered implementors"]);
    }

    #[test]
    fn every_name_of_the_schema_is_written() {
        let code = complete(
            "type Query { my_user(user_id: ID): HTTPError } type HTTPError { myURL: String } \
             input user_filter { user_name: String }",
        );
        assert_contains(
            &code,
            &[
                "#[graphql(name = \"my_user\")]\n    pub async fn my_user(",
                "#[graphql(name = \"user_id\")] user_id: Option<async_graphql::ID>",
                "#[graphql(name = \"HTTPError\")]\npub struct HTTPError {",
                "#[graphql(name = \"myURL\")]\n",
                "#[graphql(name = \"user_filter\")]\n",
                "#[graphql(name = \"user_name\")]\n    pub user_name: Option<String>,",
            ],
        );
    }

    #[test]
    fn object_fields_with_arguments_become_resolver_methods() {
        let code = complete(
            "type Query { user: User } type User { name: String posts(first: Int!): [String!]! } \
             type Feed { posts(first: Int!): String }",
        );
        assert_contains(
            &code,
            &[
                "#[graphql(name = \"User\", complex)]\npub struct User {",
                "#[async_graphql::ComplexObject]\nimpl User {",
                "pub async fn posts(&self, #[graphql(name = \"first\")] first: i32) -> async_graphql::Result<Vec<String>>",
                "not implemented: field `User.posts`",
                "#[async_graphql::Object(name = \"Feed\")]\nimpl Feed {",
            ],
        );
        assert!(!code.contains("pub posts:"), "{code}");
    }

    #[test]
    fn recursive_fields_are_boxed() {
        let code = complete(
            "type Query { employee: Employee } \
             type Employee { manager: Employee reports: [Employee!]! office: Office badge: Badge } \
             type Office { head: Employee! } type Badge { number: Int } \
             input Filter { not: Filter any: [Filter!] }",
        );
        assert_contains(
            &code,
            &[
                "pub manager: Option<Box<Employee>>,",
                "pub reports: Vec<Employee>,",
                "pub office: Option<Box<Office>>,",
                "pub badge: Option<Badge>,",
                "pub head: Box<Employee>,",
                "pub not: Option<Box<Filter>>,",
                "pub any: Option<Vec<Filter>>,",
            ],
        );
    }

    #[test]
    fn an_interface_and_its_members_box_the_same_fields() {
        let code = complete(
            "interface Owned { owner: User } type User { pinned: Repo } type Query { owned: Owned } \
             type Repo implements Owned { owner: User } type Gist implements Owned { owner: User }",
        );
        assert_contains(&code, &["ty = \"Option<Box<User>>\""]);
        let field = "#[graphql(name = \"owner\", owned)]\n    pub owner: Option<Box<User>>,";
        assert_eq!(code.matches(field).count(), 2, "{code}");
    }

    #[test]
    fn a_scalar_is_a_type_with_its_own_name() {
        let code = complete("scalar DateTime type Query { now: DateTime! }");
        assert_contains(
            &code,
            &[
                "pub struct DateTime(pub async_graphql::Value);",
                "#[async_graphql::Scalar(name = \"DateTime\")]\nimpl async_graphql::ScalarType for DateTime {",
            ],
        );
    }

    #[test]
    fn deprecations_are_in_the_schema() {
        let code = complete(
            "type Query { old: Role @deprecated(reason: \"Use \\\"new\\\"\") } enum Role { GUEST @deprecated(reason: \"Gone\") }",
        );
        assert_contains(
            &code,
            &[
                r#"#[graphql(name = "old", deprecation = "Use \"new\"")]"#,
                r#"#[graphql(name = "GUEST", deprecation = "Gone")]"#,
            ],
        );
    }

    #[test]
    fn default_values_are_in_the_schema() {
        let code = complete(
            "interface Pager { page(size: Int! = 5): Int } type Feed implements Pager { page(size: Int! = 5): Int } \
             type Query { users(first: Int! = 10, role: Role = GUEST): Feed } enum Role { GUEST } \
             type Subscription { ticks(every: Float! = 1): Int } input Filter { name: String = \"a\" }",
        );
        assert_contains(
            &code,
            &[
                r#"arg(name = "size", ty = "i32", default_with = "5")"#,
                r#"pub async fn page(&self, #[graphql(name = "size", default_with = "5")] size: i32)"#,
                r#"#[graphql(name = "first", default_with = "10")] first: i32"#,
                r#"#[graphql(name = "role", default_with = "Some(Role::Guest)")] role: Option<Role>"#,
                r#"#[graphql(name = "every", default_with = "1.0")] every: f64"#,
                r#"#[graphql(name = "name", default_with = "Some(String::from(\"a\"))")]"#,
            ],
        );
        assert!(!code.contains("has no default for"), "{code}");
    }

    #[test]
    fn a_default_that_the_schema_cannot_have_is_reported_in_a_comment() {
        let code = complete(
            "type Query { find(filter: Filter = { limit: 1 }): Int } input Filter { limit: Int since: Time = \"now\" } \
             scalar Time",
        );
        assert_contains(
            &code,
            &[
                "    // The generated schema has no default for `filter`. The source schema has: {limit: 1}\n    \
                 #[graphql(name = \"find\")]",
                "    // The generated schema has no default for `since`. The source schema has: \"now\"\n    \
                 #[graphql(name = \"since\")]",
            ],
        );
    }

    #[test]
    fn an_interface_keeps_the_argument_names_of_its_fields() {
        let interface = |argument: &str| {
            complete(&format!(
                "interface Author {{ posts({argument}: ID): Int }} type Guest implements Author {{ posts({argument}: ID): Int }} \
                 type Query {{ author: Author }}"
            ))
        };
        assert_contains(
            &interface("after_id"),
            &["#[graphql(name = \"Author\", rename_args = \"snake_case\")]\npub enum Author {"],
        );
        assert_contains(
            &interface("afterId"),
            &["#[graphql(name = \"Author\")]\npub enum Author {"],
        );
    }

    #[test]
    fn types_that_no_field_refers_to_are_registered() {
        let code = complete("type Query { id: ID } type Extra { id: ID } input Unused { id: ID }");
        assert_contains(
            &code,
            &[".register_output_type::<Extra>()", ".register_input_type::<Unused>()"],
        );
    }

    #[test]
    fn a_partial_output_imports_what_it_uses() {
        let schema = parse_graphql_sdl_string(
            "type Query { user(filter: Filter): User } type Mutation { reset: Payload } \
             type User { id: ID } type Payload { query: Query } input Filter { id: ID }",
        )
        .expect("the schema is valid");
        let generator = RustGenerator::new();
        let types = generator.generate_types(&schema).expect("types");
        assert_contains(&types, &["\nuse super::resolvers::Query;\n"]);
        let resolvers = generator.generate_resolvers(&schema).expect("resolvers");
        assert_contains(&resolvers, &["\nuse super::types::{Filter, Payload, User};\n"]);
        let definition = generator.generate_schema_definition(&schema).expect("schema");
        assert_contains(
            &definition,
            &[
                "\nuse super::types::{Filter, Payload, User};\n",
                "\nuse super::resolvers::{Mutation, Query};\n",
            ],
        );
        let complete = generator.generate_complete(&schema).expect("all");
        assert!(!complete.contains("use super::types"), "{complete}");
    }

    #[test]
    fn an_interface_that_async_graphql_cannot_express_is_an_error() {
        for (sdl, message) in [
            (
                "interface Node { id: ID } type Query { node: Node }",
                "'Query.node' returns the interface 'Node'",
            ),
            (
                "interface Node { id: ID } type User implements Node { name: String } type Query { user: User }",
                "'User.id' is missing",
            ),
            (
                "interface Node { id: ID } type User implements Node { id: Int } type Query { user: User }",
                "cannot convert the type of 'User.id'",
            ),
            (
                "interface Node { a(b_c: Int, dE: Int): ID } type User implements Node { a(b_c: Int, dE: Int): ID } \
                 type Query { user: User }",
                "cannot keep the argument names of the interface 'Node': b_c, dE",
            ),
        ] {
            let schema = parse_graphql_sdl_string(sdl).expect("the parser accepts the schema");
            let error = RustGenerator::new()
                .generate_complete(&schema)
                .expect_err(sdl)
                .to_string();
            assert!(error.contains(message), "{sdl}: {error}");
        }
    }
}
