//! GraphQL Schema Definition Language (SDL) builder.
//!
//! This module consolidates SDL reconstruction logic extracted from all language-specific
//! generators (Python, TypeScript, Ruby, PHP) into a single, language-agnostic builder.
//! Rather than duplicating SDL generation logic across each generator, they can now use
//! `SdlBuilder` to produce consistent GraphQL SDL output.
//!
//! # Overview
//!
//! The `SdlBuilder` struct takes a parsed `GraphQLSchema` and reconstructs the original
//! GraphQL Schema Definition Language as a string. This is essential for:
//!
//! - Embedding SDL in generated code (as type definitions, schema constants, etc.)
//! - Exporting the schema for use with GraphQL tools (Apollo, graphql-core, etc.)
//! - Documenting the resolved schema structure
//!
//! # Example
//!
//! ```ignore
//! use spikard_cli::codegen::graphql::sdl::SdlBuilder;
//! use spikard_cli::codegen::graphql::spec_parser::GraphQLSchema;
//!
//! let builder = SdlBuilder::new(&schema);
//! let sdl = builder.build();
//! assert!(sdl.contains("type Query"));
//! ```
//!
//! # Built-in Type Handling
//!
//! The builder leaves out the scalars that every GraphQL implementation defines: String, Int, Float,
//! Boolean and ID. It declares every other scalar of the schema, also common ones such as `DateTime`.
//!
//! # Root Types
//!
//! The root types are `Query`, `Mutation` and `Subscription`. The output has a schema definition only
//! when another type has the name of a root type that the schema does not use.
//!
//! # Features
//!
//! - **Consistent formatting**: All SDL output follows GraphQL specification formatting
//! - **Description handling**: Preserves type descriptions as `"""..."""` comments
//! - **Deprecation support**: Includes `@deprecated(reason: "...")` directives
//! - **Complete coverage**: Handles Objects, `InputObjects`, Enums, Scalars, Unions, Interfaces
//! - **Field arguments**: Properly formats field arguments with default values

use crate::codegen::common::graphql_string;
use crate::codegen::graphql::spec_parser::{
    GraphQLEnumValue, GraphQLField, GraphQLInputField, GraphQLSchema, TypeKind,
};
use std::collections::BTreeSet;

/// The scalars that a schema does not declare.
const BUILT_IN_SCALARS: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];

/// Builds GraphQL Schema Definition Language (SDL) from a parsed schema.
///
/// This struct consolidates SDL generation logic across all language generators,
/// producing consistent, spec-compliant SDL output regardless of the target language.
///
/// The builder is language-agnostic; it produces pure GraphQL SDL without any
/// language-specific code generation artifacts.
pub struct SdlBuilder<'a> {
    /// Reference to the parsed GraphQL schema.
    schema: &'a GraphQLSchema,
}

impl<'a> SdlBuilder<'a> {
    /// Create a new SDL builder for the given schema.
    ///
    /// # Arguments
    ///
    /// * `schema` - A reference to the parsed GraphQL schema
    ///
    /// # Returns
    ///
    /// A new `SdlBuilder` instance ready to generate SDL.
    #[must_use]
    pub const fn new(schema: &'a GraphQLSchema) -> Self {
        Self { schema }
    }

    /// Build and return the complete SDL string.
    ///
    /// This is the main entry point that orchestrates the SDL generation process.
    /// It handles directives, root types (Query, Mutation, Subscription), and all
    /// custom types defined in the schema.
    ///
    /// # Returns
    ///
    /// A formatted GraphQL SDL string.
    #[must_use]
    pub fn build(&self) -> String {
        let mut sdl = String::new();

        sdl.push_str(&self.format_schema_definition());

        sdl.push_str(&self.format_directives());

        sdl.push_str(&self.format_queries());

        sdl.push_str(&self.format_mutations());

        sdl.push_str(&self.format_subscriptions());

        sdl.push_str(&self.format_types());

        sdl.trim_end().to_string()
    }

    /// Format the schema definition, if the names of the root types do not say enough.
    fn format_schema_definition(&self) -> String {
        let hidden = ["Mutation", "Subscription"]
            .iter()
            .any(|name| self.schema.types.contains_key(*name));
        if !hidden {
            return String::new();
        }

        let mut result = String::from("schema {\n");
        for (operation, type_name, fields) in [
            ("query", "Query", &self.schema.queries),
            ("mutation", "Mutation", &self.schema.mutations),
            ("subscription", "Subscription", &self.schema.subscriptions),
        ] {
            if !fields.is_empty() {
                result.push_str(&format!("  {operation}: {type_name}\n"));
            }
        }
        result.push_str("}\n\n");
        result
    }

    /// The `implements` clause of an object or interface type, with a space before it.
    fn format_implements(&self, name: &str) -> String {
        let declared = self
            .schema
            .types
            .get(name)
            .into_iter()
            .flat_map(|definition| &definition.interfaces);
        let interfaces: BTreeSet<&str> = self
            .schema
            .types
            .values()
            .filter(|definition| definition.kind == TypeKind::Interface)
            .filter(|interface| interface.possible_types.iter().any(|possible| possible == name))
            .map(|interface| &interface.name)
            .chain(declared)
            .map(String::as_str)
            .collect();
        if interfaces.is_empty() {
            return String::new();
        }
        let interfaces: Vec<&str> = interfaces.into_iter().collect();
        format!(" implements {}", interfaces.join(" & "))
    }

    /// Format all directives from the schema.
    fn format_directives(&self) -> String {
        let mut result = String::new();

        for directive in &self.schema.directives {
            if let Some(desc) = &directive.description {
                result.push_str(&format_description(desc, ""));
            }

            result.push_str("directive @");
            result.push_str(&directive.name);

            if !directive.arguments.is_empty() {
                result.push('(');
                for (i, arg) in directive.arguments.iter().enumerate() {
                    if i > 0 {
                        result.push_str(", ");
                    }
                    result.push_str(&arg.name);
                    result.push_str(": ");
                    result.push_str(&self.format_gql_type(
                        &arg.type_name,
                        arg.is_nullable,
                        arg.is_list,
                        arg.list_item_nullable,
                    ));
                    if let Some(default) = &arg.default_value {
                        result.push_str(" = ");
                        result.push_str(default);
                    }
                }
                result.push(')');
            }

            if directive.repeatable {
                result.push_str(" repeatable");
            }

            if !directive.locations.is_empty() {
                result.push_str(" on ");
                result.push_str(&directive.locations.join(" | "));
            }
            result.push_str("\n\n");
        }

        result
    }

    /// Format the Query type and its fields.
    fn format_queries(&self) -> String {
        let mut result = String::new();

        if !self.schema.queries.is_empty() {
            result.push_str(&format!("type Query{} {{\n", self.format_implements("Query")));
            for field in &self.schema.queries {
                result.push_str(&self.format_field(field));
            }
            result.push_str("}\n\n");
        }

        result
    }

    /// Format the Mutation type and its fields.
    fn format_mutations(&self) -> String {
        let mut result = String::new();

        if !self.schema.mutations.is_empty() {
            result.push_str(&format!("type Mutation{} {{\n", self.format_implements("Mutation")));
            for field in &self.schema.mutations {
                result.push_str(&self.format_field(field));
            }
            result.push_str("}\n\n");
        }

        result
    }

    /// Format the Subscription type and its fields.
    fn format_subscriptions(&self) -> String {
        let mut result = String::new();

        if !self.schema.subscriptions.is_empty() {
            result.push_str(&format!(
                "type Subscription{} {{\n",
                self.format_implements("Subscription")
            ));
            for field in &self.schema.subscriptions {
                result.push_str(&self.format_field(field));
            }
            result.push_str("}\n\n");
        }

        result
    }

    /// Format all custom types (Objects, Enums, Inputs, Scalars, Unions, Interfaces).
    fn format_types(&self) -> String {
        let mut result = String::new();

        for (type_name, type_def) in &self.schema.types {
            if BUILT_IN_SCALARS.contains(&type_name.as_str()) {
                continue;
            }

            if let Some(desc) = &type_def.description {
                result.push_str(&format_description(desc, ""));
            }

            match type_def.kind {
                TypeKind::Object => {
                    result.push_str("type ");
                    result.push_str(&type_def.name);
                    result.push_str(&self.format_implements(&type_def.name));
                    result.push_str(" {\n");
                    for field in &type_def.fields {
                        result.push_str(&self.format_field(field));
                    }
                    result.push_str("}\n\n");
                }
                TypeKind::InputObject => {
                    result.push_str(&self.format_input_objects_single(&type_def.name, &type_def.input_fields));
                }
                TypeKind::Enum => {
                    result.push_str(&self.format_enums_single(&type_def.name, &type_def.enum_values));
                }
                TypeKind::Scalar => {
                    result.push_str("scalar ");
                    result.push_str(&type_def.name);
                    result.push_str("\n\n");
                }
                TypeKind::Union => {
                    result.push_str("union ");
                    result.push_str(&type_def.name);
                    result.push_str(" = ");
                    result.push_str(&type_def.possible_types.join(" | "));
                    result.push_str("\n\n");
                }
                TypeKind::Interface => {
                    result.push_str("interface ");
                    result.push_str(&type_def.name);
                    result.push_str(&self.format_implements(&type_def.name));
                    result.push_str(" {\n");
                    for field in &type_def.fields {
                        result.push_str(&self.format_field(field));
                    }
                    result.push_str("}\n\n");
                }
                _ => {}
            }
        }

        result
    }

    /// Format all enum types.
    #[allow(dead_code)]
    fn format_enums(&self) -> String {
        let mut result = String::new();

        for (type_name, type_def) in &self.schema.types {
            if BUILT_IN_SCALARS.contains(&type_name.as_str()) {
                continue;
            }

            if type_def.kind == TypeKind::Enum {
                result.push_str(&self.format_enums_single(&type_def.name, &type_def.enum_values));
            }
        }

        result
    }

    /// Format a single enum type.
    fn format_enums_single(&self, name: &str, values: &[GraphQLEnumValue]) -> String {
        let mut result = String::new();

        result.push_str("enum ");
        result.push_str(name);
        result.push_str(" {\n");

        for value in values {
            if let Some(desc) = &value.description {
                result.push_str(&format_description(desc, "  "));
            }

            result.push_str("  ");
            result.push_str(&value.name);

            if value.is_deprecated {
                if let Some(reason) = &value.deprecation_reason {
                    result.push_str(" @deprecated(reason: ");
                    result.push_str(&graphql_string(reason));
                    result.push(')');
                } else {
                    result.push_str(" @deprecated");
                }
            }

            result.push('\n');
        }

        result.push_str("}\n\n");
        result
    }

    /// Format all input object types.
    #[allow(dead_code)]
    fn format_input_objects(&self) -> String {
        let mut result = String::new();

        for (type_name, type_def) in &self.schema.types {
            if BUILT_IN_SCALARS.contains(&type_name.as_str()) {
                continue;
            }

            if type_def.kind == TypeKind::InputObject {
                result.push_str(&self.format_input_objects_single(&type_def.name, &type_def.input_fields));
            }
        }

        result
    }

    /// Format a single input object type.
    fn format_input_objects_single(&self, name: &str, fields: &[GraphQLInputField]) -> String {
        let mut result = String::new();

        result.push_str("input ");
        result.push_str(name);
        result.push_str(" {\n");

        for field in fields {
            if let Some(desc) = &field.description {
                result.push_str(&format_description(desc, "  "));
            }

            result.push_str("  ");
            result.push_str(&field.name);
            result.push_str(": ");
            result.push_str(&self.format_gql_type(
                &field.type_name,
                field.is_nullable,
                field.is_list,
                field.list_item_nullable,
            ));

            if let Some(default) = &field.default_value {
                result.push_str(" = ");
                result.push_str(default);
            }

            result.push('\n');
        }

        result.push_str("}\n\n");
        result
    }

    /// Format all union types.
    #[allow(dead_code)]
    fn format_unions(&self) -> String {
        let mut result = String::new();

        for (type_name, type_def) in &self.schema.types {
            if BUILT_IN_SCALARS.contains(&type_name.as_str()) {
                continue;
            }

            if type_def.kind == TypeKind::Union {
                result.push_str("union ");
                result.push_str(&type_def.name);
                result.push_str(" = ");
                result.push_str(&type_def.possible_types.join(" | "));
                result.push_str("\n\n");
            }
        }

        result
    }

    /// Format a single field line for inclusion in a type definition.
    ///
    /// Generates field definition syntax with:
    /// - Field name
    /// - Arguments (if any)
    /// - Return type
    /// - Deprecation directive (if applicable)
    ///
    /// # Example output
    ///
    /// ```text
    ///   user(id: String!): User
    ///   posts(limit: Int): [Post!]!
    ///   deprecated_field: String @deprecated(reason: "Use newField instead")
    /// ```
    fn format_field(&self, field: &GraphQLField) -> String {
        let mut result = String::new();

        if let Some(desc) = &field.description {
            result.push_str(&format_description(desc, "  "));
        }

        result.push_str("  ");
        result.push_str(&field.name);

        if !field.arguments.is_empty() {
            result.push('(');
            for (i, arg) in field.arguments.iter().enumerate() {
                if i > 0 {
                    result.push_str(", ");
                }
                result.push_str(&arg.name);
                result.push_str(": ");
                result.push_str(&self.format_gql_type(
                    &arg.type_name,
                    arg.is_nullable,
                    arg.is_list,
                    arg.list_item_nullable,
                ));
                if let Some(default) = &arg.default_value {
                    result.push_str(" = ");
                    result.push_str(default);
                }
            }
            result.push(')');
        }

        result.push_str(": ");
        result.push_str(&self.format_gql_type(
            &field.type_name,
            field.is_nullable,
            field.is_list,
            field.list_item_nullable,
        ));

        if let Some(reason) = &field.deprecation_reason {
            result.push_str(" @deprecated(reason: ");
            result.push_str(&graphql_string(reason));
            result.push(')');
        }

        result.push('\n');
        result
    }

    /// Format a GraphQL type with proper null/list notation.
    ///
    /// Converts the builder's internal representation back to GraphQL SDL format:
    /// - Non-nullable: `Type!`
    /// - Nullable: `Type`
    /// - List of non-nullable items: `[Type!]`
    /// - List of nullable items: `[Type]`
    /// - Non-nullable list: `[Type]!` or `[Type!]!`
    ///
    /// # Arguments
    ///
    /// * `type_name` - The base type name (may include existing notation which is stripped)
    /// * `is_nullable` - Whether the type itself is nullable
    /// * `is_list` - Whether the type is a list
    /// * `list_item_nullable` - Whether items in the list are nullable
    ///
    /// # Returns
    ///
    /// A properly formatted GraphQL type string.
    ///
    /// # Example
    ///
    /// ```text
    /// format_gql_type("String", false, false, false) => "String!"
    /// format_gql_type("String", true, false, false) => "String"
    /// format_gql_type("String", false, true, false) => "[String!]!"
    /// format_gql_type("String", true, true, true) => "[String]"
    /// ```
    fn format_gql_type(&self, type_name: &str, is_nullable: bool, is_list: bool, list_item_nullable: bool) -> String {
        let clean_type = type_name.trim_matches(|c| c == '!' || c == '[' || c == ']');

        let mut result = if is_list {
            if list_item_nullable {
                format!("[{clean_type}]")
            } else {
                format!("[{clean_type}!]")
            }
        } else {
            clean_type.to_string()
        };

        if !is_nullable {
            result.push('!');
        }

        result
    }
}

/// Format a description as a block string that ends its line.
fn format_description(description: &str, indent: &str) -> String {
    let text = description.replace("\"\"\"", "\\\"\"\"");
    // A quote or backslash at the end would change the closing quotes. The blank line is not part of the value.
    let separator = if text.ends_with(['"', '\\']) {
        format!("\n{indent}")
    } else {
        String::new()
    };
    format!("{indent}\"\"\"{text}{separator}\"\"\"\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::graphql::spec_parser::parse_graphql_sdl_string;
    use std::collections::BTreeMap;

    #[test]
    fn test_format_gql_type_non_nullable() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", false, false, false), "String!");
        assert_eq!(builder.format_gql_type("User", false, false, false), "User!");
    }

    #[test]
    fn test_format_gql_type_nullable() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", true, false, false), "String");
        assert_eq!(builder.format_gql_type("User", true, false, false), "User");
    }

    #[test]
    fn test_format_gql_type_non_nullable_list_non_nullable_items() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", false, true, false), "[String!]!");
    }

    #[test]
    fn test_format_gql_type_non_nullable_list_nullable_items() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", false, true, true), "[String]!");
    }

    #[test]
    fn test_format_gql_type_nullable_list_non_nullable_items() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", true, true, false), "[String!]");
    }

    #[test]
    fn test_format_gql_type_nullable_list_nullable_items() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String", true, true, true), "[String]");
    }

    #[test]
    fn test_format_gql_type_strips_existing_notation() {
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };
        let builder = SdlBuilder::new(&schema);

        assert_eq!(builder.format_gql_type("String!", false, false, false), "String!");
        assert_eq!(builder.format_gql_type("[String!]!", false, true, false), "[String!]!");
        assert_eq!(builder.format_gql_type("String!", true, false, false), "String");
    }

    /// Parses `sdl`, builds it again and parses the result.
    fn rebuild(sdl: &str) -> (String, GraphQLSchema) {
        let schema = parse_graphql_sdl_string(sdl).expect("the source is valid");
        let rebuilt = SdlBuilder::new(&schema).build();
        let parsed = parse_graphql_sdl_string(&rebuilt).unwrap_or_else(|error| panic!("{error}\n{rebuilt}"));
        (rebuilt, parsed)
    }

    /// Asserts that the schema survives a round trip, and returns the SDL that was built.
    fn assert_same(sdl: &str) -> String {
        let (rebuilt, parsed) = rebuild(sdl);
        let source = parse_graphql_sdl_string(sdl).expect("the source is valid");
        assert_eq!(
            serde_json::to_value(&parsed).expect("the model serialises"),
            serde_json::to_value(&source).expect("the model serialises"),
            "{rebuilt}"
        );
        rebuilt
    }

    #[test]
    fn every_declared_scalar_is_declared_again() {
        let rebuilt = assert_same(
            "scalar DateTime scalar Date scalar Time scalar JSON scalar Upload scalar Money \
             type Query { now: DateTime! price: Money }",
        );
        for scalar in ["DateTime", "Date", "Time", "JSON", "Upload", "Money"] {
            let declaration = format!("scalar {scalar}");
            assert!(rebuilt.lines().any(|line| line == declaration), "{rebuilt}");
        }
        assert!(!rebuilt.contains("scalar ID"));
    }

    #[test]
    fn objects_and_interfaces_keep_their_interfaces() {
        let rebuilt = assert_same(
            "interface Named { name: String } \
             interface Node { id: ID! } \
             interface Resource implements Node { id: ID! } \
             type Query implements Node { id: ID! node: Node } \
             type User implements Named & Node & Resource { id: ID! name: String }",
        );
        assert!(
            rebuilt.contains("type User implements Named & Node & Resource {"),
            "{rebuilt}"
        );
        assert!(rebuilt.contains("interface Resource implements Node {"), "{rebuilt}");
        assert!(rebuilt.contains("type Query implements Node {"), "{rebuilt}");
    }

    #[test]
    fn a_repeatable_directive_stays_repeatable() {
        let sdl = assert_same(
            "directive @tag(name: String!) repeatable on OBJECT \
             directive @once on OBJECT type Query { id: ID }",
        );
        assert!(
            sdl.contains("directive @tag(name: String!) repeatable on OBJECT"),
            "{sdl}"
        );
        assert!(sdl.contains("directive @once on OBJECT"), "{sdl}");
    }

    #[test]
    fn a_directive_definition_is_valid_again() {
        let rebuilt = assert_same(
            "directive @auth(role: String = \"admin\") on FIELD_DEFINITION | ENUM_VALUE type Query { id: ID }",
        );
        assert!(rebuilt.contains("on FIELD_DEFINITION | ENUM_VALUE"), "{rebuilt}");
    }

    #[test]
    fn extensions_and_custom_root_types_are_in_the_output() {
        let (rebuilt, parsed) = rebuild(
            "schema { query: Root } type Root { id: ID } extend type Root { user: User } type User { root: Root }",
        );
        assert_eq!(parsed.queries.len(), 2, "{rebuilt}");
        assert!(rebuilt.contains("root: Query"), "{rebuilt}");
    }

    #[test]
    fn a_plain_type_with_the_name_of_a_root_type_stays_a_plain_type() {
        let rebuilt = assert_same("schema { query: Query } type Query { last: Mutation } type Mutation { id: ID }");
        assert!(rebuilt.starts_with("schema {\n  query: Query\n}"), "{rebuilt}");
    }
}
