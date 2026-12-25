//! The default values of arguments and input fields as Rust expressions.

use super::base::type_identifier;
use crate::codegen::graphql::spec_parser::{GraphQLArgument, GraphQLInputField, GraphQLSchema, TypeKind};
use graphql_parser::query::{Definition, OperationDefinition, Selection, Value, parse_query};
use spikard_codegen::escape::{IdentifierKind, Language, rust};

/// An argument or an input field.
pub(super) struct InputValue<'a> {
    name: &'a str,
    type_name: &'a str,
    is_nullable: bool,
    is_list: bool,
    list_item_nullable: bool,
    default_value: Option<&'a str>,
}

impl<'a> From<&'a GraphQLArgument> for InputValue<'a> {
    fn from(argument: &'a GraphQLArgument) -> Self {
        Self {
            name: &argument.name,
            type_name: &argument.type_name,
            is_nullable: argument.is_nullable,
            is_list: argument.is_list,
            list_item_nullable: argument.list_item_nullable,
            default_value: argument.default_value.as_deref(),
        }
    }
}

impl<'a> From<&'a GraphQLInputField> for InputValue<'a> {
    fn from(field: &'a GraphQLInputField) -> Self {
        Self {
            name: &field.name,
            type_name: &field.type_name,
            is_nullable: field.is_nullable,
            is_list: field.is_list,
            list_item_nullable: field.list_item_nullable,
            default_value: field.default_value.as_deref(),
        }
    }
}

impl InputValue<'_> {
    /// The default option of a `graphql` attribute, with a comma before it. It is empty for a default
    /// that has no Rust expression, which [`Self::gen_lost_default`] reports.
    pub(super) fn gen_default(&self, schema: &GraphQLSchema) -> String {
        self.expression(schema).map_or_else(String::new, |expression| {
            format!(", default_with = {}", rust::string_literal(&expression))
        })
    }

    /// A comment that names a default that the generated schema does not have.
    pub(super) fn gen_lost_default(&self, schema: &GraphQLSchema, indent: usize) -> String {
        match self.default_value {
            Some(text) if self.expression(schema).is_none() => {
                let message = format!(
                    "The generated schema has no default for `{}`. The source schema has: {text}",
                    self.name
                );
                format!("{}{}\n", " ".repeat(indent), rust::comment(&message, indent))
            }
            _ => String::new(),
        }
    }

    /// The default as an expression of the Rust type. Input objects and custom scalars have none.
    fn expression(&self, schema: &GraphQLSchema) -> Option<String> {
        let document = format!("{{ field(argument: {}) }}", self.default_value?);
        let query = parse_query::<String>(&document).ok()?;
        let [Definition::Operation(OperationDefinition::SelectionSet(selection))] = query.definitions.as_slice() else {
            return None;
        };
        let [Selection::Field(field)] = selection.items.as_slice() else {
            return None;
        };
        let [(_, value)] = field.arguments.as_slice() else {
            return None;
        };

        optional(value, self.is_nullable, |value| {
            if !self.is_list {
                return named_expression(schema, self.type_name, value);
            }
            // GraphQL reads a single value as a list with one item.
            let items = match value {
                Value::List(items) => items.as_slice(),
                item => std::slice::from_ref(item),
            };
            let items: Option<Vec<String>> = items
                .iter()
                .map(|item| {
                    optional(item, self.list_item_nullable, |item| {
                        named_expression(schema, self.type_name, item)
                    })
                })
                .collect();
            Some(format!("vec![{}]", items?.join(", ")))
        })
    }
}

/// `value` as an `Option` if it is nullable, with `expression` for a value that is not null.
fn optional<'a>(
    value: &Value<'a, String>,
    is_nullable: bool,
    expression: impl FnOnce(&Value<'a, String>) -> Option<String>,
) -> Option<String> {
    match (value, is_nullable) {
        (Value::Null, true) => Some("None".to_string()),
        (Value::Null, false) => None,
        (value, true) => expression(value).map(|inner| format!("Some({inner})")),
        (value, false) => expression(value),
    }
}

fn named_expression(schema: &GraphQLSchema, type_name: &str, value: &Value<'_, String>) -> Option<String> {
    match (type_name, value) {
        ("Int", Value::Int(number)) => Some(i32::try_from(number.as_i64()?).ok()?.to_string()),
        ("Float", Value::Int(number)) => Some(format!("{}.0", number.as_i64()?)),
        ("Float", Value::Float(number)) if number.is_finite() => Some(format!("{number:?}")),
        ("Boolean", Value::Boolean(flag)) => Some(flag.to_string()),
        ("String", Value::String(text)) => Some(format!("String::from({})", rust::string_literal(text))),
        ("ID", Value::String(text)) => Some(format!("async_graphql::ID::from({})", rust::string_literal(text))),
        ("ID", Value::Int(number)) => Some(format!("async_graphql::ID::from(\"{}\")", number.as_i64()?)),
        (_, Value::Enum(name)) => {
            let definition = schema.types.get(type_name)?;
            let is_value = definition.enum_values.iter().any(|value| &value.name == name);
            (definition.kind == TypeKind::Enum && is_value).then(|| {
                format!(
                    "{}::{}",
                    type_identifier(Language::Rust, type_name),
                    rust::identifier(name, IdentifierKind::Variant)
                )
            })
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::InputValue;
    use crate::codegen::graphql::spec_parser::parse_graphql_sdl_string;

    #[test]
    fn a_default_is_an_expression_of_the_rust_type() {
        for (input, expected) in [
            ("Int! = 10", Some("10")),
            ("Int = -5", Some("Some(-5)")),
            ("Int = null", Some("None")),
            ("Float! = 2", Some("2.0")),
            ("Float! = 1.5", Some("1.5")),
            ("Float! = 3.0", Some("3.0")),
            ("Boolean = true", Some("Some(true)")),
            (r#"String! = "a \"b\" \\""#, Some(r#"String::from("a \"b\" \\")"#)),
            ("ID! = 7", Some("async_graphql::ID::from(\"7\")")),
            ("ID! = \"x\"", Some("async_graphql::ID::from(\"x\")")),
            ("Role! = SUPER_ADMIN", Some("Role::SuperAdmin")),
            ("[Role!]! = [GUEST]", Some("vec![Role::Guest]")),
            ("[Int]! = [1, null]", Some("vec![Some(1), None]")),
            ("[Int!] = 3", Some("Some(vec![3])")),
            ("[Int!]! = []", Some("vec![]")),
            ("Int! = 3000000000", None),
            ("Int! = \"1\"", None),
            ("Role! = OTHER", None),
            ("Filter = { limit: 1 }", None),
            ("DateTime = \"now\"", None),
            ("Int!", None),
        ] {
            let sdl = format!(
                "type Query {{ find(value: {input}): Int }} enum Role {{ SUPER_ADMIN GUEST }} \
                 input Filter {{ limit: Int }} scalar DateTime"
            );
            let schema = parse_graphql_sdl_string(&sdl).expect("the schema is valid");
            let argument = &schema.queries[0].arguments[0];
            assert_eq!(
                InputValue::from(argument).expression(&schema).as_deref(),
                expected,
                "{input}"
            );
        }
    }
}
