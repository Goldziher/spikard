//! PHP GraphQL code generator.
//!
//! This generator produces type-safe PHP code for GraphQL resolver implementations.
//! Generated code uses webonyx/graphql-php for type definitions with PHP 8.2+,
//! strict types, full type hints, and `PHPDoc` annotations compliant with PSR-12.

use super::GraphQLGenerator;
use crate::codegen::graphql::spec_parser::{
    GraphQLArgument, GraphQLField, GraphQLInputField, GraphQLSchema, GraphQLType, TypeKind,
};
use anyhow::{Result, anyhow, bail};
use graphql_parser::schema::{Definition, TypeDefinition, Value, parse_schema};
use heck::ToShoutySnakeCase;
use spikard_codegen::escape::{IdentifierKind, Language, Scope, php};
use std::collections::{BTreeMap, BTreeSet};

const BUILT_IN_SCALARS: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];
/// The directives that every version of webonyx/graphql-php brings along. `specifiedBy` and `oneOf`
/// are not among them.
const BUILT_IN_DIRECTIVES: [&str; 3] = ["skip", "include", "deprecated"];
/// The type of an object of which `PHPDoc` cannot say more.
const ANY_OBJECT: &str = "array<string, mixed>";

#[derive(Default, Debug, Clone, Copy)]
pub struct PhpGenerator;

/// The classes of the types. Every type has one instance, which `TypeRegistry` creates on first use.
struct Classes {
    by_type: BTreeMap<String, String>,
}

impl Classes {
    fn new(schema: &GraphQLSchema) -> Self {
        // The names that the generated file imports or declares besides the types.
        let mut taken: BTreeSet<String> = ["type", "typeregistry"].map(str::to_owned).into();
        let mut by_type = BTreeMap::new();
        let mut claim = |name: &str, suffix: &str| {
            let class = format!("{name}{suffix}");
            let mut candidate = class.clone();
            let mut number = 2;
            // PHP ignores the case of a class name, and `UserInput` can be an object beside the input `User`.
            while !taken.insert(candidate.to_ascii_lowercase()) {
                candidate = format!("{class}{number}");
                number += 1;
            }
            by_type.insert(name.to_owned(), candidate);
        };
        for (name, fields) in root_types(schema) {
            if !fields.is_empty() {
                claim(name, "Type");
            }
        }
        for (name, definition) in declared_types(schema) {
            match definition.kind {
                TypeKind::InputObject => claim(name, "InputType"),
                TypeKind::Union => claim(name, "UnionType"),
                _ => claim(name, "Type"),
            }
        }
        Self { by_type }
    }

    /// The class for a type name. The fallback only serves schemas that `ensure_declared` refuses.
    fn class(&self, name: &str) -> String {
        self.by_type
            .get(name)
            .map_or_else(|| format!("{name}Type"), String::clone)
    }

    /// The expression for the instance of a type.
    fn instance(&self, name: &str) -> String {
        format!("TypeRegistry::{}()", accessor(&self.class(name)))
    }
}

/// `UserType` as `userType`.
fn accessor(class: &str) -> String {
    let mut characters = class.chars();
    characters.next().map_or_else(String::new, |first| {
        format!("{}{}", first.to_ascii_lowercase(), characters.as_str())
    })
}

fn root_types(schema: &GraphQLSchema) -> [(&'static str, &[GraphQLField]); 3] {
    [
        ("Query", &schema.queries),
        ("Mutation", &schema.mutations),
        ("Subscription", &schema.subscriptions),
    ]
}

fn declared_types(schema: &GraphQLSchema) -> impl Iterator<Item = (&String, &GraphQLType)> {
    schema
        .types
        .iter()
        .filter(|(name, _)| !BUILT_IN_SCALARS.contains(&name.as_str()))
}

/// Refuse a schema that uses a type without declaring it.
fn ensure_declared(schema: &GraphQLSchema) -> Result<()> {
    let is_declared = |name: &str| {
        BUILT_IN_SCALARS.contains(&name)
            || schema.types.contains_key(name)
            || root_types(schema)
                .iter()
                .any(|(root, fields)| *root == name && !fields.is_empty())
    };
    let types = schema.types.values();
    let fields = types
        .clone()
        .flat_map(|definition| &definition.fields)
        .chain(root_types(schema).into_iter().flat_map(|(_, fields)| fields));
    let arguments = fields
        .clone()
        .flat_map(|field| &field.arguments)
        .chain(schema.directives.iter().flat_map(|directive| &directive.arguments));
    let names = fields
        .map(|field| &field.type_name)
        .chain(arguments.map(|argument| &argument.type_name))
        .chain(
            types
                .clone()
                .flat_map(|definition| &definition.input_fields)
                .map(|field| &field.type_name),
        )
        .chain(types.flat_map(|definition| definition.possible_types.iter().chain(&definition.interfaces)));
    for name in names {
        if !is_declared(name) {
            bail!("The GraphQL schema uses the type `{name}` and does not declare it");
        }
    }
    Ok(())
}

/// The interfaces that the type `name` implements. A root type is not among the types of the schema,
/// so only the interface tells.
fn interfaces_setting(name: &str, schema: &GraphQLSchema, classes: &Classes) -> Option<Setting> {
    let declared = schema.types.get(name).map(|definition| &definition.interfaces);
    let interfaces: Vec<_> = declared_types(schema)
        .filter(|(_, other)| other.kind == TypeKind::Interface)
        .filter(|(interface, definition)| {
            definition.possible_types.iter().any(|object| object == name)
                || declared.is_some_and(|declared| declared.contains(interface))
        })
        .map(|(interface, _)| classes.instance(interface))
        .collect();
    (!interfaces.is_empty()).then(|| Setting {
        key: "interfaces",
        value: array(&interfaces, true),
    })
}

/// The method of the resolver class for each of `fields`. PHP ignores the case of a method name.
fn resolver_methods(fields: &[GraphQLField]) -> Vec<String> {
    let mut names = Scope::new(Language::Php);
    fields
        .iter()
        .map(|field| names.claim(&field.name, IdentifierKind::Function).to_string())
        .collect()
}

/// The entries `description` and `deprecationReason` of a type, a field, an argument or a value.
fn documentation(description: Option<&String>, deprecation_reason: Option<&String>) -> Vec<String> {
    [("description", description), ("deprecationReason", deprecation_reason)]
        .into_iter()
        .filter_map(|(key, text)| Some(format!("'{key}' => {}", php::string_literal(text?))))
        .collect()
}

/// A default value, which the schema model keeps in GraphQL notation, as a PHP expression.
fn default_value(literal: &str) -> Result<String> {
    let source = format!("type Holder {{ field(argument: Int = {literal}): Int }}");
    let document = parse_schema::<String>(&source)
        .map_err(|error| anyhow!("The default value `{literal}` is not a GraphQL value: {error}"))?;
    let value = document.definitions.iter().find_map(|definition| match definition {
        Definition::TypeDefinition(TypeDefinition::Object(holder)) => {
            holder.fields.first()?.arguments.first()?.default_value.as_ref()
        }
        _ => None,
    });
    php_value(value.ok_or_else(|| anyhow!("The default value `{literal}` is not a GraphQL value"))?)
}

fn php_value(value: &Value<'_, String>) -> Result<String> {
    Ok(match value {
        Value::Int(number) => number
            .as_i64()
            .ok_or_else(|| anyhow!("The default value {number:?} is too large"))?
            .to_string(),
        Value::Float(number) => format!("{number:?}"),
        Value::String(text) => php::string_literal(text).to_string(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Null => "null".to_owned(),
        // The generated enum types use the name of a value as its value.
        Value::Enum(name) => format!("'{name}'"),
        Value::List(items) => {
            let items = items.iter().map(php_value).collect::<Result<Vec<_>>>()?;
            format!("[{}]", items.join(", "))
        }
        Value::Object(fields) => {
            let fields = fields
                .iter()
                .map(|(name, value)| Ok(format!("'{name}' => {}", php_value(value)?)))
                .collect::<Result<Vec<_>>>()?;
            format!("[{}]", fields.join(", "))
        }
        Value::Variable(name) => bail!("The default value refers to the variable `{name}`"),
    })
}

/// One element of the array that configures a type.
struct Setting {
    key: &'static str,
    value: String,
}

/// A class for a type of the schema.
fn type_class(comment: &str, class: &str, base: &str, setup: &str, settings: &[Setting]) -> String {
    let settings: String = settings
        .iter()
        .map(|Setting { key, value }| format!("            '{key}' => {value},\n"))
        .collect();
    format!(
        "/**\n * {comment}\n */\n\
         final class {class} extends \\GraphQL\\Type\\Definition\\{base}\n{{\n    \
         public function __construct()\n    {{\n{setup}        \
         parent::__construct([\n{settings}        ]);\n    }}\n}}\n\n"
    )
}

/// `entries` as an array, or as a function that returns it. With a function a type can refer to one
/// that refers back.
fn array(entries: &[String], is_lazy: bool) -> String {
    let start = if is_lazy { "static fn (): array => " } else { "" };
    let entries: String = entries
        .iter()
        .map(|entry| format!("                {entry},\n"))
        .collect();
    format!("{start}[\n{entries}            ]")
}

/// The settings that every type has.
fn type_settings(name: &str, description: Option<&String>) -> Vec<Setting> {
    let mut settings = vec![Setting {
        key: "name",
        value: format!("'{name}'"),
    }];
    settings.extend(description.map(|text| Setting {
        key: "description",
        value: php::string_literal(text).to_string(),
    }));
    settings
}

fn file_header(namespace: &str) -> String {
    format!(
        "<?php\n\
         // DO NOT EDIT - Auto-generated by Spikard CLI\n\
         //\n\
         // This file was automatically generated from your GraphQL schema.\n\
         // Any manual changes will be overwritten on the next generation.\n\n\
         declare(strict_types=1);\n\n\
         namespace {namespace};\n\n"
    )
}

impl PhpGenerator {
    /// Map GraphQL scalar type to webonyx/graphql-php Type constant
    /// String → "`Type::string()`", Int → "`Type::int()`", Float → "`Type::float()`",
    /// Boolean → "`Type::boolean()`", ID → "`Type::id()`"
    fn map_scalar_type(&self, gql_type: &str, classes: Option<&Classes>) -> String {
        let base_type = gql_type.trim_matches(|c| c == '!' || c == '[' || c == ']');

        match base_type {
            "String" => "Type::string()".to_string(),
            "Int" => "Type::int()".to_string(),
            "Float" => "Type::float()".to_string(),
            "Boolean" => "Type::boolean()".to_string(),
            "ID" => "Type::id()".to_string(),
            custom => classes.map_or_else(
                || format!("TypeRegistry::{}()", accessor(&format!("{custom}Type"))),
                |classes| classes.instance(custom),
            ),
        }
    }

    /// Map GraphQL type to webonyx/graphql-php Type with proper nullability
    /// Returns `Type::nonNull(Type::string())`, `Type::listOf`(...), etc.
    fn map_type_with_nullability(
        &self,
        field_type: &str,
        is_nullable: bool,
        is_list: bool,
        list_item_nullable: bool,
        classes: Option<&Classes>,
    ) -> String {
        let base = self.map_scalar_type(field_type, classes);

        let with_list = if is_list {
            if list_item_nullable {
                format!("Type::listOf({base})")
            } else {
                format!("Type::listOf(Type::nonNull({base}))")
            }
        } else {
            base
        };

        if is_nullable {
            with_list
        } else {
            format!("Type::nonNull({with_list})")
        }
    }

    /// Format a GraphQL type with proper null/list notation
    #[allow(dead_code)]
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

    fn argument_config(&self, argument: &GraphQLArgument, classes: &Classes) -> Result<String> {
        let mut entries = vec![format!(
            "'type' => {}",
            self.map_type_with_nullability(
                &argument.type_name,
                argument.is_nullable,
                argument.is_list,
                argument.list_item_nullable,
                Some(classes),
            )
        )];
        entries.extend(documentation(argument.description.as_ref(), None));
        if let Some(literal) = &argument.default_value {
            entries.push(format!("'defaultValue' => {}", default_value(literal)?));
        }
        Ok(format!("'{}' => [{}]", argument.name, entries.join(", ")))
    }

    fn arguments_config(&self, arguments: &[GraphQLArgument], classes: &Classes) -> Result<String> {
        let arguments = arguments
            .iter()
            .map(|argument| self.argument_config(argument, classes))
            .collect::<Result<Vec<_>>>()?;
        Ok(format!("'args' => [{}]", arguments.join(", ")))
    }

    /// `resolver` is the method that gives the value. Without one the value comes from the parent.
    fn field_config(&self, field: &GraphQLField, resolver: Option<&str>, classes: &Classes) -> Result<String> {
        let mut entries = vec![format!(
            "'type' => {}",
            self.map_type_with_nullability(
                &field.type_name,
                field.is_nullable,
                field.is_list,
                field.list_item_nullable,
                Some(classes),
            )
        )];
        if !field.arguments.is_empty() {
            entries.push(self.arguments_config(&field.arguments, classes)?);
        }
        entries.extend(documentation(
            field.description.as_ref(),
            field.deprecation_reason.as_ref(),
        ));
        entries.extend(resolver.map(|method| format!("'resolve' => [$resolver, '{method}']")));
        Ok(format!("'{}' => [{}]", field.name, entries.join(", ")))
    }

    fn fields_setting(&self, fields: &[GraphQLField], classes: &Classes) -> Result<Setting> {
        let fields = fields
            .iter()
            .map(|field| self.field_config(field, None, classes))
            .collect::<Result<Vec<_>>>()?;
        Ok(Setting {
            key: "fields",
            value: array(&fields, true),
        })
    }

    fn input_field_config(&self, field: &GraphQLInputField, classes: &Classes) -> Result<String> {
        let mut entries = vec![format!(
            "'type' => {}",
            self.map_type_with_nullability(
                &field.type_name,
                field.is_nullable,
                field.is_list,
                field.list_item_nullable,
                Some(classes),
            )
        )];
        entries.extend(documentation(field.description.as_ref(), None));
        if let Some(literal) = &field.default_value {
            entries.push(format!("'defaultValue' => {}", default_value(literal)?));
        }
        Ok(format!("'{}' => [{}]", field.name, entries.join(", ")))
    }

    fn declared_class(
        &self,
        name: &str,
        definition: &GraphQLType,
        schema: &GraphQLSchema,
        classes: &Classes,
    ) -> Result<String> {
        let mut settings = type_settings(name, definition.description.as_ref());
        let mut comment = name.to_owned();
        let base = match definition.kind {
            TypeKind::Object => {
                settings.push(self.fields_setting(&definition.fields, classes)?);
                settings.extend(interfaces_setting(name, schema, classes));
                "ObjectType"
            }
            TypeKind::Interface => {
                comment.push_str("\n *\n * The key `__typename` of a resolved value names its object type.");
                settings.push(self.fields_setting(&definition.fields, classes)?);
                settings.extend(interfaces_setting(name, schema, classes));
                "InterfaceType"
            }
            TypeKind::Union => {
                comment.push_str("\n *\n * The key `__typename` of a resolved value names its object type.");
                let members: Vec<_> = definition
                    .possible_types
                    .iter()
                    .map(|member| classes.instance(member))
                    .collect();
                settings.push(Setting {
                    key: "types",
                    value: array(&members, true),
                });
                "UnionType"
            }
            TypeKind::Enum => {
                let values: Vec<_> = definition
                    .enum_values
                    .iter()
                    .map(|value| {
                        let mut entries = vec![format!("'value' => '{}'", value.name)];
                        entries.extend(documentation(
                            value.description.as_ref(),
                            value.deprecation_reason.as_ref(),
                        ));
                        format!("'{}' => [{}]", value.name, entries.join(", "))
                    })
                    .collect();
                settings.push(Setting {
                    key: "values",
                    value: array(&values, false),
                });
                "EnumType"
            }
            TypeKind::InputObject => {
                let fields = definition
                    .input_fields
                    .iter()
                    .map(|field| self.input_field_config(field, classes))
                    .collect::<Result<Vec<_>>>()?;
                settings.push(Setting {
                    key: "fields",
                    value: array(&fields, true),
                });
                "InputObjectType"
            }
            TypeKind::Scalar => {
                comment.push_str("\n *\n * The schema does not say how its values look, so they pass unchanged.");
                settings.push(Setting {
                    key: "serialize",
                    value: "static fn (mixed $value): mixed => $value".to_owned(),
                });
                "CustomScalarType"
            }
            TypeKind::List | TypeKind::NonNull => bail!("`{name}` is a wrapper and not a type that a schema declares"),
        };
        Ok(type_class(&comment, &classes.class(name), base, "", &settings))
    }

    fn root_class(
        &self,
        name: &str,
        fields: &[GraphQLField],
        schema: &GraphQLSchema,
        classes: &Classes,
    ) -> Result<String> {
        let entries = fields
            .iter()
            .zip(resolver_methods(fields))
            .map(|(field, method)| self.field_config(field, Some(&method), classes))
            .collect::<Result<Vec<_>>>()?;
        let mut settings = type_settings(name, None);
        settings.push(Setting {
            key: "fields",
            value: array(&entries, true),
        });
        settings.extend(interfaces_setting(name, schema, classes));
        Ok(type_class(
            &format!("{name} type"),
            &classes.class(name),
            "ObjectType",
            &format!("        $resolver = new \\GraphQL\\Resolvers\\{name}Resolver();\n"),
            &settings,
        ))
    }

    fn registry(&self, classes: &Classes) -> String {
        let types: Vec<_> = classes
            .by_type
            .values()
            .map(|class| {
                let name = accessor(class);
                format!(
                    "    private static ?{class} ${name} = null;\n\n    \
                     public static function {name}(): {class}\n    {{\n        \
                     return self::${name} ??= new {class}();\n    }}\n"
                )
            })
            .collect();
        format!(
            "/**\n * The one instance of every type. webonyx/graphql-php refuses a schema that has two for one name.\n */\n\
             final class TypeRegistry\n{{\n{}}}\n",
            types.join("\n")
        )
    }

    fn resolver_return_native_type(&self, field: &GraphQLField, schema: &GraphQLSchema) -> String {
        let base_type = if field.is_list {
            "array"
        } else {
            self.php_native_base_type(&field.type_name, schema)
        };

        if field.is_nullable && base_type != "mixed" {
            format!("?{base_type}")
        } else {
            base_type.to_owned()
        }
    }

    fn php_native_base_type(&self, type_name: &str, schema: &GraphQLSchema) -> &'static str {
        match type_name {
            "String" | "ID" => "string",
            "Int" => "int",
            "Float" => "float",
            "Boolean" => "bool",
            custom => match schema.types.get(custom).map(|definition| definition.kind) {
                Some(TypeKind::Enum) => "string",
                Some(TypeKind::Object | TypeKind::InputObject | TypeKind::Interface | TypeKind::Union) => "array",
                _ => "mixed",
            },
        }
    }

    fn resolver_arg_doc_type(&self, field: &GraphQLField, schema: &GraphQLSchema) -> String {
        let entries = field.arguments.iter().map(|argument| {
            let doc_type = self.graphql_phpdoc_type(
                &argument.type_name,
                argument.is_nullable,
                argument.is_list,
                argument.list_item_nullable,
                schema,
                &mut BTreeSet::new(),
            );
            (argument.name.as_str(), argument.is_nullable, doc_type)
        });
        shape(entries)
    }

    /// `expanded` has the types that the documentation already spells out. `PHPDoc` cannot name a
    /// shape, so a type that comes again, for example within itself, becomes an array of anything.
    fn graphql_phpdoc_type(
        &self,
        type_name: &str,
        is_nullable: bool,
        is_list: bool,
        list_item_nullable: bool,
        schema: &GraphQLSchema,
        expanded: &mut BTreeSet<String>,
    ) -> String {
        let base_type = self.graphql_phpdoc_base_type(type_name, schema, expanded);
        let or_null = |doc_type: String, is_nullable: bool| {
            if is_nullable && doc_type != "mixed" {
                format!("{doc_type}|null")
            } else {
                doc_type
            }
        };
        let wrapped = if is_list {
            format!("list<{}>", or_null(base_type, list_item_nullable))
        } else {
            base_type
        };
        or_null(wrapped, is_nullable)
    }

    fn graphql_phpdoc_base_type(
        &self,
        type_name: &str,
        schema: &GraphQLSchema,
        expanded: &mut BTreeSet<String>,
    ) -> String {
        let native = self.php_native_base_type(type_name, schema);
        let Some(definition) = schema.types.get(type_name).filter(|_| native == "array") else {
            return native.to_owned();
        };
        if !expanded.insert(type_name.to_owned()) {
            return ANY_OBJECT.to_owned();
        }
        if definition.kind == TypeKind::Union {
            let mut members: Vec<String> = Vec::new();
            for member in &definition.possible_types {
                let doc_type = self.graphql_phpdoc_base_type(member, schema, expanded);
                if !members.contains(&doc_type) {
                    members.push(doc_type);
                }
            }
            return if members.is_empty() {
                ANY_OBJECT.to_owned()
            } else {
                members.join("|")
            };
        }
        let fields = definition.fields.iter().map(|field| {
            (
                field.name.as_str(),
                &field.type_name,
                field.is_nullable,
                field.is_list,
                field.list_item_nullable,
            )
        });
        let input_fields = definition.input_fields.iter().map(|field| {
            (
                field.name.as_str(),
                &field.type_name,
                field.is_nullable,
                field.is_list,
                field.list_item_nullable,
            )
        });
        let entries: Vec<_> = fields
            .chain(input_fields)
            .map(|(name, field_type, is_nullable, is_list, list_item_nullable)| {
                let doc_type =
                    self.graphql_phpdoc_type(field_type, is_nullable, is_list, list_item_nullable, schema, expanded);
                (name, is_nullable, doc_type)
            })
            .collect();
        if entries.is_empty() {
            return ANY_OBJECT.to_owned();
        }
        shape(entries.into_iter())
    }

    fn resolver_class(&self, name: &str, fields: &[GraphQLField], schema: &GraphQLSchema) -> String {
        let methods: Vec<_> = fields
            .iter()
            .zip(resolver_methods(fields))
            .map(|(field, method)| {
                let args_doc_type = self.resolver_arg_doc_type(field, schema);
                let return_doc_type = self.graphql_phpdoc_type(
                    &field.type_name,
                    field.is_nullable,
                    field.is_list,
                    field.list_item_nullable,
                    schema,
                    &mut BTreeSet::new(),
                );
                let return_native_type = self.resolver_return_native_type(field, schema);
                format!(
                    "    /**\n     \
                     * @param array<string, mixed>|object|null $root\n     \
                     * @param {args_doc_type} $args\n     \
                     * @return {return_doc_type}\n     \
                     */\n    \
                     public function {method}(object|array|null $root, array $args): {return_native_type}\n    {{\n        \
                     throw new \\RuntimeException('Not implemented: {name}.{}');\n    }}\n\n",
                    field.name
                )
            })
            .collect();
        format!(
            "/**\n * {name} Resolver\n */\nfinal class {name}Resolver\n{{\n{}}}\n\n",
            methods.concat()
        )
    }
}

/// An array shape for entries of a name, whether the entry can be missing, and a type.
fn shape<'a>(entries: impl Iterator<Item = (&'a str, bool, String)>) -> String {
    let entries: Vec<_> = entries
        .map(|(name, is_optional, doc_type)| format!("{name}{}: {doc_type}", if is_optional { "?" } else { "" }))
        .collect();
    format!("array{{{}}}", entries.join(", "))
}

impl GraphQLGenerator for PhpGenerator {
    fn generate_complete(&self, schema: &GraphQLSchema) -> Result<String> {
        let mut code = String::new();

        code.push_str("<?php\n");
        code.push_str("// DO NOT EDIT - Auto-generated by Spikard CLI\n");
        code.push_str("//\n");
        code.push_str("// This file was automatically generated from your GraphQL schema.\n");
        code.push_str("// Any manual changes will be overwritten on the next generation.\n\n");
        code.push_str("declare(strict_types=1);\n\n");

        let types = self.generate_types(schema)?;
        let resolvers = self.generate_resolvers(schema)?;
        let schema_def = self.generate_schema_definition(schema)?;

        fn strip_header(s: &str) -> String {
            s.lines()
                .skip_while(|line| !line.starts_with("namespace"))
                .collect::<Vec<_>>()
                .join("\n")
        }

        code.push_str(&strip_header(&types));
        code.push_str("\n\n");
        code.push_str(&strip_header(&resolvers));
        code.push_str("\n\n");
        code.push_str(&strip_header(&schema_def));

        Ok(code)
    }

    fn generate_types(&self, schema: &GraphQLSchema) -> Result<String> {
        ensure_declared(schema)?;
        let classes = Classes::new(schema);
        let mut code = file_header("GraphQL\\Types");
        // Only `Type`: a generated class can be called like any of the others, such as `EnumType`.
        code.push_str("use GraphQL\\Type\\Definition\\Type;\n\n");

        for (name, definition) in declared_types(schema) {
            code.push_str(&self.declared_class(name, definition, schema, &classes)?);
        }
        for (name, fields) in root_types(schema) {
            if !fields.is_empty() {
                code.push_str(&self.root_class(name, fields, schema, &classes)?);
            }
        }
        code.push_str(&self.registry(&classes));

        Ok(code)
    }

    fn generate_resolvers(&self, schema: &GraphQLSchema) -> Result<String> {
        let mut code = file_header("GraphQL\\Resolvers");
        for (name, fields) in root_types(schema) {
            if !fields.is_empty() {
                code.push_str(&self.resolver_class(name, fields, schema));
            }
        }

        Ok(code)
    }

    fn generate_schema_definition(&self, schema: &GraphQLSchema) -> Result<String> {
        let classes = Classes::new(schema);
        let mut settings = String::new();
        for (name, fields) in root_types(schema) {
            if !fields.is_empty() {
                settings.push_str(&format!(
                    "            '{}' => {},\n",
                    name.to_ascii_lowercase(),
                    classes.instance(name)
                ));
            }
        }
        // webonyx/graphql-php does not find a type that only an interface leads to.
        let types: Vec<_> = declared_types(schema).map(|(name, _)| classes.instance(name)).collect();
        if !types.is_empty() {
            settings.push_str(&format!("            'types' => {},\n", array(&types, false)));
        }
        let mut directives = Vec::new();
        for directive in &schema.directives {
            if BUILT_IN_DIRECTIVES.contains(&directive.name.as_str()) {
                continue;
            }
            let mut entries = vec![format!("'name' => '{}'", directive.name)];
            entries.extend(documentation(directive.description.as_ref(), None));
            let locations: Vec<_> = directive
                .locations
                .iter()
                // The parser calls a location `FieldDefinition` or `FIELD_DEFINITION`, as its source does.
                .map(|location| php::string_literal(&location.to_shouty_snake_case()).to_string())
                .collect();
            entries.push(format!("'locations' => [{}]", locations.join(", ")));
            entries.push(self.arguments_config(&directive.arguments, &classes)?);
            directives.push(format!(
                "'{}' => new \\GraphQL\\Type\\Definition\\Directive([{}])",
                directive.name,
                entries.join(", ")
            ));
        }
        if !directives.is_empty() {
            // By name, so that a declared directive replaces one that a later version of the library has.
            directives.insert(0, "...\\GraphQL\\GraphQL::getStandardDirectives()".to_owned());
            settings.push_str(&format!(
                "            'directives' => array_values({}),\n",
                array(&directives, false)
            ));
        }

        let mut code = file_header("GraphQL");
        if !directives.is_empty() {
            code.push_str("use GraphQL\\Type\\Definition\\Type;\n");
        }
        code.push_str(&format!(
            "use GraphQL\\Type\\Schema;\n\
             use GraphQL\\Types\\TypeRegistry;\n\n\
             /**\n * GraphQL Schema Definition\n * Auto-generated by Spikard CLI\n *\n \
             * Builds and exposes the executable GraphQL schema\n */\n\
             final class AppSchema\n{{\n    \
             /**\n     * Build and return the GraphQL schema\n     *\n     * @return Schema\n     */\n    \
             public static function build(): Schema\n    {{\n        \
             return new Schema([\n{settings}        ]);\n    }}\n}}\n"
        ));

        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::graphql::spec_parser::{GraphQLArgument, GraphQLField};
    use std::collections::BTreeMap;

    #[test]
    fn test_map_scalar_types() {
        let generator = PhpGenerator;
        assert_eq!(generator.map_scalar_type("String", None), "Type::string()");
        assert_eq!(generator.map_scalar_type("Int", None), "Type::int()");
        assert_eq!(generator.map_scalar_type("Float", None), "Type::float()");
        assert_eq!(generator.map_scalar_type("Boolean", None), "Type::boolean()");
        assert_eq!(generator.map_scalar_type("ID", None), "Type::id()");
    }

    #[test]
    fn test_map_type_non_nullable() {
        let generator = PhpGenerator;
        let result = generator.map_type_with_nullability("String", false, false, false, None);
        assert_eq!(result, "Type::nonNull(Type::string())");
    }

    #[test]
    fn test_map_type_nullable() {
        let generator = PhpGenerator;
        let result = generator.map_type_with_nullability("String", true, false, false, None);
        assert_eq!(result, "Type::string()");
    }

    #[test]
    fn test_map_type_list() {
        let generator = PhpGenerator;
        let result = generator.map_type_with_nullability("String", false, true, false, None);
        assert_eq!(result, "Type::nonNull(Type::listOf(Type::nonNull(Type::string())))");
    }

    #[test]
    fn test_map_type_nullable_list_nullable_items() {
        let generator = PhpGenerator;
        let result = generator.map_type_with_nullability("Int", true, true, true, None);
        assert_eq!(result, "Type::listOf(Type::int())");
    }

    #[test]
    fn test_format_gql_type_non_nullable() {
        let generator = PhpGenerator;
        assert_eq!(generator.format_gql_type("String", false, false, false), "String!");
        assert_eq!(generator.format_gql_type("User", false, false, false), "User!");
    }

    #[test]
    fn test_format_gql_type_nullable() {
        let generator = PhpGenerator;
        assert_eq!(generator.format_gql_type("String", true, false, false), "String");
        assert_eq!(generator.format_gql_type("User", true, false, false), "User");
    }

    #[test]
    fn test_format_gql_type_list() {
        let generator = PhpGenerator;
        assert_eq!(generator.format_gql_type("String", false, true, false), "[String!]!");
        assert_eq!(generator.format_gql_type("String", true, true, true), "[String]");
    }

    #[test]
    fn test_generate_types_empty_schema() {
        let generator = PhpGenerator;
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };

        let result = generator.generate_types(&schema).unwrap();
        assert!(result.contains("<?php"));
        assert!(result.contains("declare(strict_types=1);"));
        assert!(result.contains("namespace GraphQL\\Types;"));
    }

    #[test]
    fn test_generate_resolvers_with_query() {
        let generator = PhpGenerator;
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
        assert!(result.contains("<?php"));
        assert!(result.contains("declare(strict_types=1);"));
        assert!(result.contains("class QueryResolver"));
        assert!(result.contains("@param array{} $args"));
        assert!(result.contains("public function hello(object|array|null $root, array $args): ?string"));
        assert!(result.contains("Not implemented: Query.hello"));
    }

    #[test]
    fn test_generate_schema_definition_with_query() {
        let generator = PhpGenerator;
        let schema = GraphQLSchema {
            types: BTreeMap::new(),
            queries: vec![GraphQLField {
                name: "user".to_string(),
                type_name: "User".to_string(),
                is_list: false,
                list_item_nullable: false,
                is_nullable: false,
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
            }],
            mutations: vec![],
            subscriptions: vec![],
            directives: vec![],
            description: None,
        };

        let result = generator.generate_schema_definition(&schema).unwrap();
        assert!(result.contains("namespace GraphQL;"));
        assert!(result.contains("class AppSchema"));
        assert!(result.contains("public static function build(): Schema"));
        assert!(result.contains("'query' => TypeRegistry::queryType(),"));
    }
}
