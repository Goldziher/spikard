//! TypeScript GraphQL code generator.
//!
//! This generator produces type-safe TypeScript code for GraphQL resolver implementations.
//! Generated code includes proper type definitions with Promise-based async resolvers
//! and imports `GraphQLResolveInfo` from the 'graphql' package for introspection support.

use super::GraphQLGenerator;
use super::base::{literal_content, type_identifier};
use crate::codegen::formatters::{Formatter, HeaderMetadata, Import, Section, TypeScriptFormatter};
use crate::codegen::graphql::sdl::{SdlBuilder, TargetLanguage, TypeMapper};
use crate::codegen::graphql::spec_parser::{GraphQLField, GraphQLSchema, TypeKind};
use anyhow::Result;
use spikard_codegen::escape::{Language, typescript};
use std::collections::BTreeSet;

#[derive(Default, Debug, Clone, Copy)]
pub struct TypeScriptGenerator;

impl TypeScriptGenerator {
    /// Reconstruct GraphQL SDL from parsed schema using shared `SdlBuilder`
    fn reconstruct_sdl(&self, schema: &GraphQLSchema) -> String {
        SdlBuilder::new(schema).build()
    }

    /// Map GraphQL type to TypeScript type with proper nullability and list handling
    #[allow(dead_code)]
    fn map_type(&self, field_type: &str, is_nullable: bool, is_list: bool) -> String {
        self.map_type_with_list_item_nullability(field_type, is_nullable, is_list, true)
    }

    /// Map GraphQL type to TypeScript with explicit list item nullability
    fn map_type_with_list_item_nullability(
        &self,
        field_type: &str,
        is_nullable: bool,
        is_list: bool,
        list_item_nullable: bool,
    ) -> String {
        self.map_type_with_schema(field_type, is_nullable, is_list, list_item_nullable, None)
    }

    /// Internal version that accepts optional schema for custom type lookups
    fn map_type_with_schema(
        &self,
        field_type: &str,
        is_nullable: bool,
        is_list: bool,
        list_item_nullable: bool,
        schema: Option<&GraphQLSchema>,
    ) -> String {
        let mapper = TypeMapper::new(TargetLanguage::TypeScript, schema);
        mapper.map_type_with_list_nullability(field_type, is_nullable, is_list, list_item_nullable)
    }

    /// Generate resolver argument type for a field
    fn gen_args_type(&self, field: &GraphQLField) -> String {
        if field.arguments.is_empty() {
            return "Record<string, never>".to_string();
        }

        let mut args = vec![];
        for arg in &field.arguments {
            let arg_type = self.map_type_with_list_item_nullability(
                &arg.type_name,
                arg.is_nullable,
                arg.is_list,
                arg.list_item_nullable,
            );

            let optional = if arg.is_nullable { "?" } else { "" };
            args.push(format!("{}{}: {}", arg.name, optional, arg_type));
        }

        format!("{{ {} }}", args.join("; "))
    }

    /// Generate resolver function type for a single field
    fn gen_resolver_function_type(&self, field: &GraphQLField) -> String {
        let args_type = self.gen_args_type(field);
        let return_type = self.map_type_with_list_item_nullability(
            &field.type_name,
            field.is_nullable,
            field.is_list,
            field.list_item_nullable,
        );

        format!(
            "  {}: (\n    parent: unknown,\n    args: {},\n    context: unknown,\n    info: GraphQLResolveInfo\n  ) => Promise<{}>;",
            field.name, args_type, return_type
        )
    }

    /// Generate resolver implementation for a single field
    fn gen_resolver_impl(&self, type_name: &str, field: &GraphQLField) -> String {
        format!(
            "  {}: async (parent, args, context, info) => {{\n    throw new Error('Not implemented: {}.{}');\n  }},",
            field.name, type_name, field.name
        )
    }

    /// Generate resolver type definition section for a set of fields
    fn gen_resolver_type_def(&self, type_name: &str, fields: &[GraphQLField]) -> String {
        if fields.is_empty() {
            return String::new();
        }

        let mut code = String::new();
        code.push_str(&format!("export type {type_name}Resolvers = {{\n"));

        for field in fields {
            code.push_str(&self.gen_resolver_function_type(field));
            code.push('\n');
        }

        code.push_str("};\n\n");
        code
    }

    /// The import of the schema types that the resolvers use, from the output of the `types` target.
    fn types_import(&self, schema: &GraphQLSchema) -> String {
        let fields = schema
            .queries
            .iter()
            .chain(&schema.mutations)
            .chain(&schema.subscriptions);
        let names: BTreeSet<String> = fields
            .flat_map(|field| {
                std::iter::once(&field.type_name).chain(field.arguments.iter().map(|argument| &argument.type_name))
            })
            .map(|name| name.trim_matches(|c| c == '!' || c == '[' || c == ']'))
            .filter(|name| !is_builtin_scalar(name) && schema.types.contains_key(*name))
            .map(declared_name)
            .collect();
        if names.is_empty() {
            return String::new();
        }
        let names = names.into_iter().collect::<Vec<_>>().join(", ");
        format!("import type {{ {names} }} from './types.js';\n")
    }

    fn render_resolvers(&self, schema: &GraphQLSchema, types_import: &str) -> String {
        let mut code = String::new();

        code.push_str("// DO NOT EDIT - Auto-generated by Spikard CLI\n");
        code.push_str("// GraphQL Resolvers\n");
        code.push_str("//\n");
        code.push_str("// This file was automatically generated from your GraphQL schema.\n");
        code.push_str("// Any manual changes will be overwritten on the next generation.\n\n");
        code.push_str("import { GraphQLResolveInfo } from 'graphql';\n");
        code.push_str(types_import);
        code.push('\n');

        if schema.queries.is_empty() {
            code.push_str("export type QueryResolvers = Record<string, never>;\n\n");
            code.push_str("export const queryResolvers: QueryResolvers = {};\n\n");
        } else {
            code.push_str(&self.gen_resolver_type_def("Query", &schema.queries));
            code.push_str(&self.gen_resolver_impl_section("Query", &schema.queries));
        }

        if schema.mutations.is_empty() {
            code.push_str("export type MutationResolvers = Record<string, never>;\n\n");
            code.push_str("export const mutationResolvers: MutationResolvers = {};\n\n");
        } else {
            code.push_str(&self.gen_resolver_type_def("Mutation", &schema.mutations));
            code.push_str(&self.gen_resolver_impl_section("Mutation", &schema.mutations));
        }

        if !schema.subscriptions.is_empty() {
            code.push_str(&self.gen_resolver_type_def("Subscription", &schema.subscriptions));
            code.push_str(&self.gen_resolver_impl_section("Subscription", &schema.subscriptions));
        }

        code
    }

    /// Generate resolver implementation section for a set of fields
    fn gen_resolver_impl_section(&self, type_name: &str, fields: &[GraphQLField]) -> String {
        if fields.is_empty() {
            return String::new();
        }

        let mut code = String::new();
        let instance_name = if let Some(first_char) = type_name.chars().next() {
            let lowercased_first = first_char.to_lowercase().to_string();
            format!("{}{}", lowercased_first, &type_name[first_char.len_utf8()..])
        } else {
            type_name.to_string()
        };
        code.push_str(&format!(
            "export const {instance_name}Resolvers: {type_name}Resolvers = {{\n"
        ));

        for field in fields {
            code.push_str(&self.gen_resolver_impl(type_name, field));
            code.push('\n');
        }

        code.push_str("};\n\n");
        code
    }
}

impl GraphQLGenerator for TypeScriptGenerator {
    #[allow(clippy::too_many_lines, reason = "renders one output document top to bottom")]
    fn generate_types(&self, schema: &GraphQLSchema) -> Result<String> {
        let mut code = String::new();

        code.push_str("// DO NOT EDIT - Auto-generated by Spikard CLI\n");
        code.push_str("// GraphQL Types\n");
        code.push_str("//\n");
        code.push_str("// This file was automatically generated from your GraphQL schema.\n");
        code.push_str("// Any manual changes will be overwritten on the next generation.\n\n");

        for (type_name, type_def) in &schema.types {
            if is_builtin_scalar(type_name) {
                continue;
            }

            match type_def.kind {
                TypeKind::Object => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));
                    code.push_str(&format!("export interface {} {{\n", declared_name(&type_def.name)));

                    for field in &type_def.fields {
                        if let Some(field_desc) = &field.description {
                            code.push_str(&format!("  {}\n", typescript::docstring(field_desc, 2)));
                        }

                        if let Some(reason) = &field.deprecation_reason {
                            code.push_str(&format!("  {}\n", deprecation(reason)));
                        }

                        let field_type = self.map_type_with_schema(
                            &field.type_name,
                            field.is_nullable,
                            field.is_list,
                            field.list_item_nullable,
                            Some(schema),
                        );
                        code.push_str(&format!("  {}: {};\n", field.name, field_type));
                    }
                    code.push_str("}\n\n");
                }
                TypeKind::InputObject => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));
                    code.push_str(&format!("export interface {} {{\n", declared_name(&type_def.name)));

                    for field in &type_def.input_fields {
                        if let Some(field_desc) = &field.description {
                            code.push_str(&format!("  {}\n", typescript::docstring(field_desc, 2)));
                        }

                        let field_type = self.map_type_with_list_item_nullability(
                            &field.type_name,
                            field.is_nullable,
                            field.is_list,
                            field.list_item_nullable,
                        );

                        code.push_str(&format!("  {}: {field_type};\n", field.name));
                    }
                    code.push_str("}\n\n");
                }
                TypeKind::Enum => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));
                    code.push_str(&format!("export enum {} {{\n", declared_name(&type_def.name)));

                    for value in &type_def.enum_values {
                        if let Some(value_desc) = &value.description {
                            code.push_str(&format!("  {}\n", typescript::docstring(value_desc, 2)));
                        }

                        if value.is_deprecated {
                            if let Some(reason) = &value.deprecation_reason {
                                code.push_str(&format!("  {}\n", deprecation(reason)));
                            } else {
                                code.push_str("  /** @deprecated */\n");
                            }
                        }

                        code.push_str(&format!("  {} = \"{}\",\n", value.name, value.name));
                    }
                    code.push_str("}\n\n");
                }
                TypeKind::Scalar => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));
                    code.push_str(&format!("export type {} = string;\n\n", declared_name(&type_def.name)));
                }
                TypeKind::Union => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));

                    let union_members = type_def
                        .possible_types
                        .iter()
                        .map(|name| declared_name(name))
                        .collect::<Vec<_>>()
                        .join(" | ");
                    code.push_str(&format!(
                        "export type {} = {union_members};\n\n",
                        declared_name(&type_def.name)
                    ));
                }
                TypeKind::Interface => {
                    let summary = type_def.description.as_deref().unwrap_or(&type_def.name);
                    code.push_str(&format!("{}\n", typescript::docstring(summary, 0)));
                    code.push_str(&format!("export interface {} {{\n", declared_name(&type_def.name)));

                    for field in &type_def.fields {
                        if let Some(field_desc) = &field.description {
                            code.push_str(&format!("  {}\n", typescript::docstring(field_desc, 2)));
                        }

                        if let Some(reason) = &field.deprecation_reason {
                            code.push_str(&format!("  {}\n", deprecation(reason)));
                        }

                        let field_type = self.map_type_with_schema(
                            &field.type_name,
                            field.is_nullable,
                            field.is_list,
                            field.list_item_nullable,
                            Some(schema),
                        );
                        code.push_str(&format!("  {}: {};\n", field.name, field_type));
                    }
                    code.push_str("}\n\n");
                }
                _ => {}
            }
        }

        if !schema.queries.is_empty() {
            code.push_str("/**\n");
            code.push_str(" * Query\n");
            code.push_str(" */\n");
            code.push_str("export interface Query {\n");

            for field in &schema.queries {
                if let Some(field_desc) = &field.description {
                    code.push_str(&format!("  {}\n", typescript::docstring(field_desc, 2)));
                }

                if let Some(reason) = &field.deprecation_reason {
                    code.push_str(&format!("  {}\n", deprecation(reason)));
                }

                let field_type = self.map_type_with_schema(
                    &field.type_name,
                    field.is_nullable,
                    field.is_list,
                    field.list_item_nullable,
                    Some(schema),
                );
                code.push_str(&format!("  {}: {};\n", field.name, field_type));
            }
            code.push_str("}\n\n");
        }

        if !schema.mutations.is_empty() {
            code.push_str("/**\n");
            code.push_str(" * Mutation\n");
            code.push_str(" */\n");
            code.push_str("export interface Mutation {\n");

            for field in &schema.mutations {
                if let Some(field_desc) = &field.description {
                    code.push_str(&format!("  {}\n", typescript::docstring(field_desc, 2)));
                }

                if let Some(reason) = &field.deprecation_reason {
                    code.push_str(&format!("  {}\n", deprecation(reason)));
                }

                let field_type = self.map_type_with_schema(
                    &field.type_name,
                    field.is_nullable,
                    field.is_list,
                    field.list_item_nullable,
                    Some(schema),
                );
                code.push_str(&format!("  {}: {};\n", field.name, field_type));
            }
            code.push_str("}\n\n");
        }

        Ok(code)
    }

    fn generate_resolvers(&self, schema: &GraphQLSchema) -> Result<String> {
        Ok(self.render_resolvers(schema, &self.types_import(schema)))
    }

    /// One file holds everything, so the resolvers do not import the types.
    fn generate_complete(&self, schema: &GraphQLSchema) -> Result<String> {
        let types = self.generate_types(schema)?;
        let resolvers = self.render_resolvers(schema, "");
        let schema_def = self.generate_schema_definition(schema)?;
        Ok(format!("{types}\n{resolvers}\n{schema_def}"))
    }

    fn generate_schema_definition(&self, schema: &GraphQLSchema) -> Result<String> {
        let formatter = TypeScriptFormatter::new();
        let mut sections = Vec::new();

        let metadata = HeaderMetadata {
            auto_generated: true,
            schema_file: None,
            generator_version: Some("0.6.2".to_string()),
        };
        let header = formatter.format_header(&metadata);
        sections.push(Section::Header(header));

        let imports = vec![Import::with_items("@graphql-tools/schema", &["makeExecutableSchema"])];
        let imports_str = formatter.format_imports(&imports);
        sections.push(Section::Imports(imports_str));

        let mut body = String::new();

        let sdl = self.reconstruct_sdl(schema);

        body.push_str("// Import your resolvers module:\n");
        body.push_str("// import { resolvers } from './resolvers';\n\n");
        body.push_str("export type Resolvers = Record<string, unknown>;\n");
        body.push_str("const resolvers: Resolvers = {};\n\n");
        body.push_str("/**\n");
        body.push_str(" * GraphQL Schema Definition Language (SDL)\n");
        body.push_str(" *\n");
        body.push_str(" * Defines all types, queries, mutations, and subscriptions\n");
        body.push_str(" * in the GraphQL schema.\n");
        body.push_str(" */\n");
        body.push_str("const typeDefs = `\n");

        for line in sdl.lines() {
            body.push_str("  ");
            body.push_str(&template_line(line));
            body.push('\n');
        }

        body.push_str("`;\n\n");

        body.push_str("/**\n");
        body.push_str(" * Executable GraphQL Schema\n");
        body.push_str(" *\n");
        body.push_str(" * Combines the type definitions with resolvers to create\n");
        body.push_str(" * a fully functional GraphQL schema ready for use with\n");
        body.push_str(" * Apollo Server, GraphQL Yoga, or similar frameworks.\n");
        body.push_str(" */\n");
        body.push_str("export const schema = makeExecutableSchema({\n");
        body.push_str("  typeDefs,\n");
        body.push_str("  resolvers,\n");
        body.push_str("});\n\n");

        body.push_str("/**\n");
        body.push_str(" * GraphQL Type Definitions\n");
        body.push_str(" *\n");
        body.push_str(" * Exported separately for advanced use cases where the SDL\n");
        body.push_str(" * string might be needed directly.\n");
        body.push_str(" */\n");
        body.push_str("export { typeDefs };\n\n");

        sections.push(Section::Body(body));

        let result = formatter.merge_sections(&sections);
        Ok(result)
    }
}

fn is_builtin_scalar(name: &str) -> bool {
    matches!(name, "String" | "Int" | "Float" | "Boolean" | "ID")
}

fn declared_name(name: &str) -> String {
    type_identifier(Language::TypeScript, name)
}

/// The tag is not part of the text of the schema, so it is added after the escaping.
fn deprecation(reason: &str) -> String {
    let reason = reason.split_whitespace().collect::<Vec<_>>().join(" ");
    typescript::docstring(&reason, 2)
        .as_str()
        .replacen("/**", "/** @deprecated", 1)
}

/// A line of a template literal.
fn template_line(line: &str) -> String {
    literal_content(&typescript::string_literal(line))
        .replace('`', "\\`")
        .replace("${", "\\${")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::graphql::spec_parser::{GraphQLArgument, GraphQLField, parse_graphql_sdl_string};
    use std::collections::BTreeMap;

    #[test]
    fn test_map_type_non_nullable() {
        let generator = TypeScriptGenerator;
        assert_eq!(generator.map_type("String", false, false), "string");
        assert_eq!(generator.map_type("Int", false, false), "number");
    }

    #[test]
    fn test_map_type_nullable() {
        let generator = TypeScriptGenerator;
        assert_eq!(generator.map_type("String", true, false), "string | null");
        assert_eq!(generator.map_type("Int", true, false), "number | null");
    }

    #[test]
    fn test_map_type_list() {
        let generator = TypeScriptGenerator;
        assert_eq!(generator.map_type("String", false, true), "(string | null)[]");
        assert_eq!(generator.map_type("Int", false, true), "(number | null)[]");
    }

    #[test]
    fn test_map_type_nullable_list() {
        let generator = TypeScriptGenerator;
        assert_eq!(generator.map_type("String", true, true), "(string | null)[] | null");
        assert_eq!(generator.map_type("Int", true, true), "(number | null)[] | null");
    }

    #[test]
    fn test_map_type_non_nullable_list_items() {
        let generator = TypeScriptGenerator;
        assert_eq!(
            generator.map_type_with_list_item_nullability("String", false, true, false),
            "string[]"
        );
        assert_eq!(
            generator.map_type_with_list_item_nullability("Int", false, true, false),
            "number[]"
        );
    }

    #[test]
    fn test_map_type_custom_type() {
        let generator = TypeScriptGenerator;
        assert_eq!(generator.map_type("User", false, false), "User");
        assert_eq!(generator.map_type("User", true, false), "User | null");
    }

    #[test]
    fn test_gen_args_type_empty() {
        let generator = TypeScriptGenerator;
        let field = GraphQLField {
            name: "hello".to_string(),
            type_name: "String".to_string(),
            is_list: false,
            list_item_nullable: false,
            is_nullable: true,
            arguments: vec![],
            description: None,
            deprecation_reason: None,
        };
        assert_eq!(generator.gen_args_type(&field), "Record<string, never>");
    }

    #[test]
    fn test_gen_args_type_with_arguments() {
        let generator = TypeScriptGenerator;
        let field = GraphQLField {
            name: "user".to_string(),
            type_name: "User".to_string(),
            is_list: false,
            list_item_nullable: false,
            is_nullable: true,
            arguments: vec![GraphQLArgument {
                name: "id".to_string(),
                type_name: "String".to_string(),
                is_nullable: false,
                is_list: false,
                list_item_nullable: false,
                default_value: None,
                description: None,
            }],
            description: None,
            deprecation_reason: None,
        };
        assert_eq!(generator.gen_args_type(&field), "{ id: string }");
    }

    #[test]
    fn test_gen_args_type_with_nullable_arguments() {
        let generator = TypeScriptGenerator;
        let field = GraphQLField {
            name: "users".to_string(),
            type_name: "User".to_string(),
            is_list: true,
            list_item_nullable: false,
            is_nullable: true,
            arguments: vec![
                GraphQLArgument {
                    name: "limit".to_string(),
                    type_name: "Int".to_string(),
                    is_nullable: true,
                    is_list: false,
                    list_item_nullable: false,
                    default_value: None,
                    description: None,
                },
                GraphQLArgument {
                    name: "offset".to_string(),
                    type_name: "Int".to_string(),
                    is_nullable: true,
                    is_list: false,
                    list_item_nullable: false,
                    default_value: None,
                    description: None,
                },
            ],
            description: None,
            deprecation_reason: None,
        };
        assert_eq!(
            generator.gen_args_type(&field),
            "{ limit?: number | null; offset?: number | null }"
        );
    }

    #[test]
    fn test_generate_resolvers_empty_schema() {
        let generator = TypeScriptGenerator;
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };

        let result = generator.generate_resolvers(&schema).unwrap();
        assert!(result.contains("import { GraphQLResolveInfo } from 'graphql';"));
        assert!(result.contains("export type QueryResolvers"));
    }

    #[test]
    fn test_generate_resolvers_with_query() {
        let generator = TypeScriptGenerator;
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![GraphQLField {
                name: "hello".to_string(),
                type_name: "String".to_string(),
                is_list: false,
                list_item_nullable: false,
                is_nullable: true,
                arguments: vec![],
                description: None,
                deprecation_reason: None,
            }],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };

        let result = generator.generate_resolvers(&schema).unwrap();
        assert!(result.contains("import { GraphQLResolveInfo } from 'graphql';"));
        assert!(result.contains("export type QueryResolvers = {"));
        assert!(result.contains("hello:"));
        assert!(result.contains("Promise<string | null>"));
        assert!(result.contains("export const queryResolvers: QueryResolvers = {"));
        assert!(result.contains("throw new Error('Not implemented: Query.hello');"));
    }

    #[test]
    fn test_generate_resolvers_with_mutation() {
        let generator = TypeScriptGenerator;
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![GraphQLField {
                name: "createUser".to_string(),
                type_name: "User".to_string(),
                is_list: false,
                list_item_nullable: false,
                is_nullable: false,
                arguments: vec![GraphQLArgument {
                    name: "name".to_string(),
                    type_name: "String".to_string(),
                    is_nullable: false,
                    is_list: false,
                    list_item_nullable: false,
                    default_value: None,
                    description: None,
                }],
                description: None,
                deprecation_reason: None,
            }],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };

        let result = generator.generate_resolvers(&schema).unwrap();
        assert!(result.contains("export type MutationResolvers = {"));
        assert!(result.contains("createUser:"));
        assert!(result.contains("Promise<User>"));
        assert!(result.contains("name: string"));
    }

    #[test]
    fn resolvers_import_the_types_they_use() {
        let schema = parse_graphql_sdl_string(
            r"
            scalar DateTime
            type Error { message: String }
            type Unused { id: ID! }
            input Filter { since: DateTime }
            type Query { errors(filter: Filter, since: DateTime): [Error!]!, count: Int! }
            type Subscription { failed: Error! }
            ",
        )
        .unwrap();

        let resolvers = TypeScriptGenerator.generate_resolvers(&schema).unwrap();
        assert!(
            resolvers.contains("import type { DateTime, Error_, Filter } from './types.js';\n"),
            "{resolvers}"
        );

        let complete = TypeScriptGenerator.generate_complete(&schema).unwrap();
        assert!(!complete.contains("./types.js"), "{complete}");
    }
}
