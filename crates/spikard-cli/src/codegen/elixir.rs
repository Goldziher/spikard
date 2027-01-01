//! Elixir code generation from `OpenAPI` schemas.

use super::ElixirDtoStyle;
use super::base::OpenApiGenerator;
use super::common::ensure_trailing_newline;
use anyhow::Result;
use openapiv3::{
    OpenAPI, Operation, Parameter, ParameterData, ParameterSchemaOrContent, PathStyle, QueryStyle, ReferenceOr, Schema,
    SchemaKind, StatusCode, StringFormat, Type, VariantOrUnknownOrEmpty,
};
use serde_json::{Map, Number, Value, json};
use spikard_codegen::backend::{Owner, ProjectFile};
use spikard_codegen::escape::{IdentifierKind, Language, Scope, elixir};
use spikard_codegen::frontend::{Diagnostic, DiagnosticKind};
use std::collections::{BTreeMap, BTreeSet};

use crate::codegen::SchemaRegistry;

/// Line length of the scaffolded `.formatter.exs`; longer bindings are broken after the `=`.
const MAX_LINE_LENGTH: usize = 120;

/// How many references a placeholder follows into each other.
const MAX_PLACEHOLDER_DEPTH: usize = 5;

/// How many references a placeholder follows in all. With the depth alone, the size of a placeholder
/// grows as a power of the number of schemas that refer to each other.
const MAX_PLACEHOLDER_REFERENCES: usize = 50;

/// The start of a reference to a component schema.
const SCHEMAS: &str = "#/components/schemas/";

/// The types without parameters that Elixir and Erlang define. A module cannot define them again.
const BUILT_IN_TYPES: &[&str] = &[
    "any",
    "arity",
    "atom",
    "binary",
    "bitstring",
    "bool",
    "boolean",
    "byte",
    "char",
    "charlist",
    "dynamic",
    "float",
    "fun",
    "function",
    "identifier",
    "integer",
    "iodata",
    "iolist",
    "keyword",
    "list",
    "map",
    "maybe_improper_list",
    "mfa",
    "module",
    "neg_integer",
    "no_return",
    "node",
    "non_neg_integer",
    "none",
    "nonempty_binary",
    "nonempty_bitstring",
    "nonempty_charlist",
    "nonempty_improper_list",
    "nonempty_list",
    "nonempty_maybe_improper_list",
    "nonempty_string",
    "number",
    "pid",
    "port",
    "pos_integer",
    "reference",
    "string",
    "struct",
    "term",
    "timeout",
    "tuple",
];

pub struct ElixirGenerator {
    spec: OpenAPI,
    registry: SchemaRegistry,
    /// The name of the type of each component schema.
    type_names: BTreeMap<String, String>,
    style: ElixirDtoStyle,
}

#[derive(Default)]
struct ElixirParamHelperUsage {
    uuid: bool,
    integer: bool,
    float: bool,
    boolean: bool,
    date: bool,
    datetime: bool,
    enum_values: bool,
}

/// A parameter of an operation, or of its path item.
struct RouteParameter<'a> {
    parameter: &'a Parameter,
    data: &'a ParameterData,
    /// The location, as `ParameterValidator` and the document write it.
    source: &'static str,
    /// The name that the runtime has the value under.
    key: String,
    /// The entry in the parameter schema, or why there is none.
    schema: Result<Value, String>,
    pointer: String,
}

/// The references that a placeholder follows.
#[derive(Default)]
struct PlaceholderReferences<'a> {
    /// The components that contain the current place.
    open: Vec<&'a str>,
    /// How many were followed so far.
    followed: usize,
}

/// The parameters of an operation, and those that the generated code does not carry.
struct RouteParameters<'a> {
    list: Vec<RouteParameter<'a>>,
    unsupported: Vec<Diagnostic>,
}

impl ElixirGenerator {
    #[must_use]
    pub fn new(spec: OpenAPI, style: ElixirDtoStyle) -> Self {
        let registry = SchemaRegistry::from_spec(&spec);
        let mut scope = Scope::new(Language::Elixir);
        for name in BUILT_IN_TYPES {
            scope.reserve(name);
        }
        let type_names = spec
            .components
            .iter()
            .flat_map(|components| &components.schemas)
            .filter(|(_, schema)| schema.as_item().is_some())
            .map(|(name, _)| (name.clone(), scope.claim(name, IdentifierKind::Variable).to_string()))
            .collect();
        Self {
            spec,
            registry,
            type_names,
            style,
        }
    }

    /// What the parameters and bodies of the document have that the generated code does not carry.
    ///
    /// # Errors
    ///
    /// Returns an error if a schema cannot be read.
    pub fn unsupported(&self) -> Result<Vec<Diagnostic>> {
        let mut unsupported: Vec<Diagnostic> = Vec::new();
        self.iter_paths(|path, method, operation| {
            let parameters = self.route_parameters(path, method, operation)?.unsupported;
            let bodies = self.unvalidated_bodies(path, method, operation)?;
            for diagnostic in parameters.into_iter().chain(bodies) {
                // The operations of a path share the parameters of its path item.
                if !unsupported.contains(&diagnostic) {
                    unsupported.push(diagnostic);
                }
            }
            Ok(())
        })?;
        Ok(unsupported)
    }

    /// Generate the router apart from the handlers, which the user completes. The router has a
    /// callback for every operation, so the compiler warns about a handler that is not defined.
    ///
    /// # Errors
    ///
    /// Returns an error if the generator does not support a construct of the schema.
    pub fn project(&self) -> Result<Vec<ProjectFile>> {
        let (router, handlers) = self.router_and_handlers()?;
        let file = |name, owner, code: String| ProjectFile {
            name,
            extension: "ex",
            owner,
            code: format!("{}\n", code.trim_end()),
        };
        let router = format!("{}{}{router}", self.generate_header(), self.generate_models()?);
        Ok(vec![
            file("router", Owner::Generator, router),
            file("handlers", Owner::User, handlers),
        ])
    }

    fn root_module_name(&self) -> String {
        let base = self
            .spec
            .info
            .title
            .split(|c: char| !c.is_ascii_alphanumeric())
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" ");

        match base.as_str() {
            "" => "GeneratedApi".to_string(),
            value => {
                let module = elixir::identifier(value, IdentifierKind::Type).to_string();
                if module.ends_with("Api") {
                    module
                } else {
                    elixir::identifier(&format!("{value} api"), IdentifierKind::Type).to_string()
                }
            }
        }
    }

    fn route_path(&self, path: &str) -> String {
        let names = route_names(path);
        path.split('/')
            .map(|segment| {
                placeholder(segment)
                    .and_then(|name| names.get(name))
                    .map_or_else(|| segment.to_string(), |name| format!(":{name}"))
            })
            .collect::<Vec<_>>()
            .join("/")
    }

    fn render_elixir_value(value: &Value, indent_level: usize) -> String {
        let indent = "  ".repeat(indent_level);
        let child_indent = "  ".repeat(indent_level + 1);

        match value {
            Value::Null => "nil".to_string(),
            Value::Bool(boolean) => boolean.to_string(),
            Value::Number(number) => number.to_string(),
            Value::String(string) => elixir::string_literal(string).to_string(),
            Value::Array(items) => {
                if items.is_empty() {
                    "[]".to_string()
                } else {
                    let rendered = items
                        .iter()
                        .map(|item| format!("{child_indent}{}", Self::render_elixir_value(item, indent_level + 1)))
                        .collect::<Vec<_>>()
                        .join(",\n");
                    format!("[\n{rendered}\n{indent}]")
                }
            }
            Value::Object(map) => {
                if map.is_empty() {
                    "%{}".to_string()
                } else {
                    let rendered = map
                        .iter()
                        .map(|(key, item)| {
                            format!(
                                "{child_indent}{} => {}",
                                elixir::string_literal(key),
                                Self::render_elixir_value(item, indent_level + 1)
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(",\n");
                    format!("%{{\n{rendered}\n{indent}}}")
                }
            }
        }
    }

    /// The JSON Schema of a body with the components that it refers to, so that the runtime can
    /// resolve every reference inside it, or why there is none.
    fn body_schema(&self, schema_ref: &ReferenceOr<Schema>) -> Result<Result<Value, String>> {
        let Some(schema) = self.resolve_schema(schema_ref) else {
            return Ok(Err("its schema is not a component".to_string()));
        };
        let mut document = serde_json::to_value(schema)?;
        let mut references = BTreeSet::new();
        let mut pending = Vec::new();
        prepare_schema(&mut document, &mut pending);
        let mut embedded = Map::new();
        while let Some(reference) = pending.pop() {
            let component = reference
                .strip_prefix(SCHEMAS)
                .and_then(|rest| rest.split('/').next())
                .filter(|name| !embedded.contains_key(*name))
                .and_then(|name| Some((name, self.spec.components.as_ref()?.schemas.get(name)?)));
            if let Some((name, component)) = component {
                let mut component = serde_json::to_value(component)?;
                prepare_schema(&mut component, &mut pending);
                embedded.insert(name.to_string(), component);
            }
            references.insert(reference);
        }
        if !embedded.is_empty() {
            document["components"] = json!({ "schemas": embedded });
        }
        let unresolved = references.iter().find(|reference| {
            reference
                .strip_prefix('#')
                .is_none_or(|pointer| document.pointer(pointer).is_none())
        });
        Ok(match unresolved {
            Some(reference) => Err(format!(
                "the reference `{reference}` does not lead to a component schema"
            )),
            None => Ok(document),
        })
    }

    /// The bodies of an operation whose schema the router does not have.
    fn unvalidated_bodies(&self, path: &str, method: &str, operation: &Operation) -> Result<Vec<Diagnostic>> {
        let owner = format!("{}/{method}", path_pointer(path));
        let request = self
            .request_body_schema(operation)
            .map(|schema| ("request", format!("{owner}/requestBody"), schema));
        let response = self
            .response_schema(operation)
            .map(|(status, schema)| ("response", format!("{owner}/responses/{status}"), schema));

        let mut unsupported = Vec::new();
        for (name, pointer, schema) in request.into_iter().chain(response) {
            if let Err(reason) = self.body_schema(schema)? {
                unsupported.push(Diagnostic {
                    kind: DiagnosticKind::Unsupported,
                    pointer,
                    message: format!("the {name} body is not validated: {reason}"),
                });
            }
        }
        Ok(unsupported)
    }

    /// The component schema that `reference` leads to, with its name.
    fn component_schema<'a>(&'a self, reference: &'a str) -> Option<(&'a str, &'a Schema)> {
        let components = self.spec.components.as_ref()?;
        follow(reference, SCHEMAS, |name| components.schemas.get(name))
    }

    fn resolve_schema<'a>(&'a self, schema_ref: &'a ReferenceOr<Schema>) -> Option<&'a Schema> {
        match schema_ref {
            ReferenceOr::Item(schema) => Some(schema),
            ReferenceOr::Reference { reference } => self.component_schema(reference).map(|(_, schema)| schema),
        }
    }

    /// The type of a schema inside another one. A component has a type of its own, so a schema that
    /// contains itself ends here.
    fn nested_typespec(&self, schema_ref: &ReferenceOr<Box<Schema>>, nullable: bool) -> String {
        let reference = match schema_ref {
            ReferenceOr::Item(schema) => return self.schema_to_typespec(schema, nullable),
            ReferenceOr::Reference { reference } => reference,
        };
        let base = self
            .component_schema(reference)
            .and_then(|(name, _)| self.type_names.get(name))
            .map_or_else(|| "term()".to_string(), |name| format!("{name}()"));
        if nullable { format!("{base} | nil") } else { base }
    }

    fn schema_to_typespec(&self, schema: &Schema, nullable: bool) -> String {
        let base = match &schema.schema_kind {
            SchemaKind::Type(Type::String(_)) => "String.t()".to_string(),
            SchemaKind::Type(Type::Number(_)) => "float()".to_string(),
            SchemaKind::Type(Type::Integer(_)) => "integer()".to_string(),
            SchemaKind::Type(Type::Boolean(_)) => "boolean()".to_string(),
            SchemaKind::Type(Type::Array(array)) => {
                let item_type = array
                    .items
                    .as_ref()
                    .map_or_else(|| "term()".to_string(), |item| self.nested_typespec(item, false));
                format!("[{item_type}]")
            }
            SchemaKind::Type(Type::Object(object)) => {
                if object.properties.is_empty() {
                    "map()".to_string()
                } else {
                    let fields = object
                        .properties
                        .iter()
                        .map(|(name, schema_ref)| {
                            let field_type = self.nested_typespec(schema_ref, !object.required.contains(name));
                            let presence = if object.required.contains(name) {
                                "required"
                            } else {
                                "optional"
                            };
                            let key_type = format!("{presence}({})", property_atom(name));
                            format!("{key_type} => {field_type}")
                        })
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("%{{{fields}}}")
                }
            }
            SchemaKind::AllOf { .. } => "map()".to_string(),
            _ => "term()".to_string(),
        };

        if nullable || schema.schema_data.nullable {
            format!("{base} | nil")
        } else {
            base
        }
    }

    /// The placeholder of a schema inside another one. `None` for a component that contains this
    /// place, or that is beyond the limits of a placeholder.
    fn nested_placeholder<'a>(
        &'a self,
        schema_ref: &'a ReferenceOr<Box<Schema>>,
        references: &mut PlaceholderReferences<'a>,
    ) -> Option<Value> {
        let reference = match schema_ref {
            ReferenceOr::Item(schema) => return Some(self.schema_placeholder(schema, references)),
            ReferenceOr::Reference { reference } => reference,
        };
        let (name, schema) = self.component_schema(reference)?;
        if references.open.contains(&name)
            || references.open.len() >= MAX_PLACEHOLDER_DEPTH
            || references.followed >= MAX_PLACEHOLDER_REFERENCES
        {
            return None;
        }
        references.followed += 1;
        references.open.push(name);
        let value = self.schema_placeholder(schema, references);
        references.open.pop();
        Some(value)
    }

    fn schema_placeholder<'a>(&'a self, schema: &'a Schema, references: &mut PlaceholderReferences<'a>) -> Value {
        if let Some(example) = schema.schema_data.example.clone() {
            return example;
        }

        match &schema.schema_kind {
            SchemaKind::Type(Type::String(string_type)) => {
                if let Some(first) = string_type.enumeration.iter().flatten().next() {
                    Value::String(first.clone())
                } else {
                    Value::String("TODO".to_string())
                }
            }
            SchemaKind::Type(Type::Number(_)) => Value::from(0.0),
            SchemaKind::Type(Type::Integer(_)) => Value::Number(Number::from(0)),
            SchemaKind::Type(Type::Boolean(_)) => Value::Bool(false),
            SchemaKind::Type(Type::Array(array)) => Value::Array(
                array
                    .items
                    .iter()
                    .filter_map(|item| self.nested_placeholder(item, references))
                    .collect(),
            ),
            SchemaKind::Type(Type::Object(object)) => {
                let mut map = Map::new();
                for (name, schema_ref) in &object.properties {
                    let value = self.nested_placeholder(schema_ref, references).unwrap_or(Value::Null);
                    map.insert(name.clone(), value);
                }
                Value::Object(map)
            }
            _ => Value::Null,
        }
    }

    /// The parameters of the path item and of the operation, whose own ones replace those with the
    /// same name and location.
    fn route_parameters<'a>(
        &'a self,
        path: &str,
        method: &str,
        operation: &'a Operation,
    ) -> Result<RouteParameters<'a>> {
        let route_names = route_names(path);
        let owner = path_pointer(path);
        let inherited = self
            .spec
            .paths
            .paths
            .get(path)
            .and_then(ReferenceOr::as_item)
            .map_or_default(|item| item.parameters.as_slice());
        let entries = [
            (owner.clone(), inherited),
            (format!("{owner}/{method}"), operation.parameters.as_slice()),
        ]
        .into_iter()
        .flat_map(|(owner, entries)| {
            entries
                .iter()
                .enumerate()
                .map(move |(index, entry)| (format!("{owner}/parameters/{index}"), entry))
        });

        let mut list: Vec<RouteParameter<'a>> = Vec::new();
        let mut unsupported = Vec::new();
        for (pointer, entry) in entries {
            let parameter = match entry {
                ReferenceOr::Item(parameter) => parameter,
                ReferenceOr::Reference { reference } => {
                    let Some(parameter) = self.component_parameter(reference) else {
                        // The front end has already reported a reference that leaves the document.
                        if reference.starts_with('#') {
                            unsupported.push(Diagnostic {
                                kind: DiagnosticKind::Unsupported,
                                pointer,
                                message: format!("the parameter `{reference}` is not a component; it was left out"),
                            });
                        }
                        continue;
                    };
                    parameter
                }
            };
            let data = parameter.parameter_data_ref();
            let source = parameter_source(parameter);
            let route_name = match parameter {
                Parameter::Path { .. } => Some(route_names.get(&data.name)),
                _ => None,
            };
            let schema = if route_name == Some(None) {
                Err(
                    "the route does not capture it, because its placeholder is not a whole segment of the path, \
                     so the handler has no value for it"
                        .to_string(),
                )
            } else {
                self.parameter_value_schema(parameter, source)?
            };
            let resolved = RouteParameter {
                parameter,
                data,
                source,
                key: route_name.flatten().unwrap_or(&data.name).clone(),
                schema,
                pointer,
            };
            match list
                .iter_mut()
                .find(|known| known.source == source && known.data.name == data.name)
            {
                Some(known) => *known = resolved,
                None => list.push(resolved),
            }
        }

        refuse_shared_names(&mut list);
        unsupported.extend(list.iter().filter_map(|parameter| {
            let reason = parameter.schema.as_ref().err()?;
            Some(Diagnostic {
                kind: DiagnosticKind::Unsupported,
                pointer: parameter.pointer.clone(),
                message: format!(
                    "the {} parameter `{}` is not validated: {reason}",
                    parameter.source, parameter.data.name
                ),
            })
        }));
        Ok(RouteParameters { list, unsupported })
    }

    fn component_parameter<'a>(&'a self, reference: &'a str) -> Option<&'a Parameter> {
        let components = self.spec.components.as_ref()?;
        follow(reference, "#/components/parameters/", |name| {
            components.parameters.get(name)
        })
        .map(|(_, parameter)| parameter)
    }

    /// The JSON Schema of a value that `ParameterValidator` can read from the request, or why it
    /// cannot. It converts single values and repeated query parameters, and resolves no reference.
    fn parameter_value_schema(&self, parameter: &Parameter, source: &str) -> Result<Result<Value, String>> {
        let data = parameter.parameter_data_ref();
        let unsupported = |reason: &str| Ok(Err(reason.to_string()));
        let ParameterSchemaOrContent::Schema(schema_ref) = &data.format else {
            return unsupported("a value with a media type is not decoded");
        };
        let Some(schema) = self.resolve_schema(schema_ref) else {
            return unsupported("its schema is not a component");
        };
        if let Parameter::Path {
            style: PathStyle::Matrix | PathStyle::Label,
            ..
        } = parameter
        {
            return unsupported("only the style `simple` is read");
        }

        let mut value = serde_json::to_value(schema)?;
        if let SchemaKind::Type(Type::Array(array)) = &schema.schema_kind {
            let repeated = matches!(
                parameter,
                Parameter::Query {
                    style: QueryStyle::Form,
                    ..
                }
            ) && data.explode != Some(false);
            if !repeated {
                return unsupported("a list is only read from a repeated query parameter");
            }
            if let Some(items) = &array.items {
                let items = match items {
                    ReferenceOr::Item(items) => Some(&**items),
                    ReferenceOr::Reference { reference } => self.component_schema(reference).map(|(_, items)| items),
                };
                let Some(items) = items.filter(|items| is_single_value(items)) else {
                    return unsupported("the items of the list are not single values");
                };
                value["items"] = numeric_bounds(serde_json::to_value(items)?);
            }
        } else if !is_single_value(schema) {
            return unsupported("it is neither a single value nor a list of them");
        }
        let mut value = numeric_bounds(value);
        value["source"] = Value::from(source);
        Ok(Ok(value))
    }

    fn parameter_schema(&self, parameters: &RouteParameters<'_>) -> Option<Value> {
        let mut properties = Map::new();
        let mut required = Vec::new();
        for parameter in &parameters.list {
            let Ok(schema) = &parameter.schema else {
                continue;
            };
            properties.insert(parameter.key.clone(), schema.clone());
            if parameter.data.required || matches!(parameter.parameter, Parameter::Path { .. }) {
                required.push(Value::from(parameter.key.clone()));
            }
        }
        if properties.is_empty() {
            return None;
        }
        Some(Value::Object(Map::from_iter([
            ("type".to_string(), Value::from("object")),
            ("properties".to_string(), Value::Object(properties)),
            ("required".to_string(), Value::Array(required)),
        ])))
    }

    fn request_body_schema<'a>(&'a self, operation: &'a Operation) -> Option<&'a ReferenceOr<Schema>> {
        let body = operation.request_body.as_ref()?;
        let request_body = match body {
            ReferenceOr::Item(item) => item,
            ReferenceOr::Reference { reference } => {
                let components = self.spec.components.as_ref()?;
                let bodies = &components.request_bodies;
                follow(reference, "#/components/requestBodies/", |name| bodies.get(name))?.1
            }
        };
        request_body.content.get("application/json")?.schema.as_ref()
    }

    /// The schema of the first successful response, with the status that it is declared for.
    fn response_schema<'a>(&'a self, operation: &'a Operation) -> Option<(&'a StatusCode, &'a ReferenceOr<Schema>)> {
        let (status, response) = operation
            .responses
            .responses
            .iter()
            .find(|(status, _)| success_status(status).is_some())?;
        let response = match response {
            ReferenceOr::Item(item) => item,
            ReferenceOr::Reference { reference } => {
                let responses = &self.spec.components.as_ref()?.responses;
                follow(reference, "#/components/responses/", |name| responses.get(name))?.1
            }
        };

        let schema = response.content.get("application/json")?.schema.as_ref()?;
        Some((status, schema))
    }

    fn route_options(
        &self,
        operation_id: &str,
        operation: &Operation,
        parameters: &RouteParameters<'_>,
    ) -> Result<(String, Vec<String>)> {
        let mut prelude = Vec::new();
        let mut options = Vec::new();

        if let Some(parameter_schema) = self.parameter_schema(parameters) {
            let attr_name = format!("{operation_id}_params_schema");
            prelude.push(format!(
                "  @{} {}\n",
                attr_name,
                Self::render_elixir_value(&parameter_schema, 1)
            ));
            options.push(format!("parameter_schema: @{attr_name}"));
        }

        if let Some(schema) = self.request_body_schema(operation)
            && let Ok(schema) = self.body_schema(schema)?
        {
            let attr_name = format!("{operation_id}_request_schema");
            prelude.push(format!("  @{} {}\n", attr_name, Self::render_elixir_value(&schema, 1)));
            options.push(format!("request_schema: @{attr_name}"));
        }

        if let Some((_, schema)) = self.response_schema(operation)
            && let Ok(schema) = self.body_schema(schema)?
        {
            let attr_name = format!("{operation_id}_response_schema");
            prelude.push(format!("  @{} {}\n", attr_name, Self::render_elixir_value(&schema, 1)));
            options.push(format!("response_schema: @{attr_name}"));
        }

        Ok((prelude.join(""), options))
    }

    /// Read the value of a parameter into `variable`.
    fn parameter_binding(&self, parameter: &RouteParameter<'_>, variable: &str) -> String {
        let getter = match parameter.parameter {
            Parameter::Path { .. } => "get_path_param",
            Parameter::Query { .. } => "get_query_param",
            Parameter::Header { .. } => "get_header",
            Parameter::Cookie { .. } => "get_cookie",
        };
        let key = elixir::string_literal(&parameter.key);
        let access = format!("Spikard.Request.{getter}(request, {key})");
        let expression = self.parameter_coercion_expr(parameter.data, &access);
        let binding = format!("    {variable} = {expression}");
        if binding.chars().count() > MAX_LINE_LENGTH {
            format!("    {variable} =\n      {expression}\n")
        } else {
            format!("{binding}\n")
        }
    }

    fn parameter_coercion_expr(&self, parameter_data: &ParameterData, access: &str) -> String {
        match &parameter_data.format {
            ParameterSchemaOrContent::Schema(schema_ref) => {
                self.schema_param_coercion_expr(schema_ref, access, &parameter_data.name)
            }
            ParameterSchemaOrContent::Content(_) => access.to_string(),
        }
    }

    fn schema_param_coercion_expr(&self, schema_ref: &ReferenceOr<Schema>, access: &str, name: &str) -> String {
        let Some(schema) = self.resolve_schema(schema_ref) else {
            return access.to_string();
        };
        self.inline_schema_param_coercion_expr(schema, access, name)
    }

    fn inline_schema_param_coercion_expr(&self, schema: &Schema, access: &str, name: &str) -> String {
        let name = elixir::string_literal(name);
        match &schema.schema_kind {
            SchemaKind::Type(Type::String(string_type)) => {
                let enum_values = string_type
                    .enumeration
                    .iter()
                    .flatten()
                    .map(|value| elixir::string_literal(value).to_string())
                    .collect::<Vec<_>>();

                if !enum_values.is_empty() {
                    return format!("coerce_enum_param!({}, {}, [{}])", access, name, enum_values.join(", "));
                }

                match &string_type.format {
                    VariantOrUnknownOrEmpty::Item(StringFormat::Date) => {
                        format!("coerce_date_param!({access}, {name})")
                    }
                    VariantOrUnknownOrEmpty::Item(StringFormat::DateTime) => {
                        format!("coerce_datetime_param!({access}, {name})")
                    }
                    VariantOrUnknownOrEmpty::Unknown(format) if format == "uuid" => {
                        format!("coerce_uuid_param!({access}, {name})")
                    }
                    _ => access.to_string(),
                }
            }
            SchemaKind::Type(Type::Integer(_)) => format!("coerce_integer_param!({access}, {name})"),
            SchemaKind::Type(Type::Number(_)) => format!("coerce_float_param!({access}, {name})"),
            SchemaKind::Type(Type::Boolean(_)) => format!("coerce_boolean_param!({access}, {name})"),
            _ => access.to_string(),
        }
    }

    fn collect_param_helper_usage(&self, parameters: &RouteParameters<'_>, usage: &mut ElixirParamHelperUsage) {
        for parameter in &parameters.list {
            if let ParameterSchemaOrContent::Schema(schema_ref) = &parameter.data.format
                && let Some(schema) = self.resolve_schema(schema_ref)
            {
                self.collect_schema_helper_usage(schema, usage);
            }
        }
    }

    fn collect_schema_helper_usage(&self, schema: &Schema, usage: &mut ElixirParamHelperUsage) {
        match &schema.schema_kind {
            SchemaKind::Type(Type::String(string_type)) => {
                if string_type.enumeration.iter().flatten().next().is_some() {
                    usage.enum_values = true;
                }
                match &string_type.format {
                    VariantOrUnknownOrEmpty::Item(StringFormat::Date) => usage.date = true,
                    VariantOrUnknownOrEmpty::Item(StringFormat::DateTime) => usage.datetime = true,
                    VariantOrUnknownOrEmpty::Unknown(format) if format == "uuid" => usage.uuid = true,
                    _ => {}
                }
            }
            SchemaKind::Type(Type::Integer(_)) => usage.integer = true,
            SchemaKind::Type(Type::Number(_)) => usage.float = true,
            SchemaKind::Type(Type::Boolean(_)) => usage.boolean = true,
            _ => {}
        }
    }

    fn render_param_helpers(&self, usage: &ElixirParamHelperUsage) -> String {
        let mut helpers = String::new();

        if usage.uuid {
            helpers.push_str(
                r#"  @uuid_regex ~r/\A[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\z/

  defp coerce_uuid_param!(nil, _name), do: nil

  defp coerce_uuid_param!(value, name) do
    if Regex.match?(@uuid_regex, value) do
      value
    else
      invalid_parameter!(name, "must be a UUID")
    end
  end

"#,
            );
        }

        if usage.integer {
            helpers.push_str(
                r#"  defp coerce_integer_param!(nil, _name), do: nil

  defp coerce_integer_param!(value, name) do
    case Integer.parse(value) do
      {integer, ""} -> integer
      _ -> invalid_parameter!(name, "must be an integer")
    end
  end

"#,
            );
        }

        if usage.float {
            helpers.push_str(
                r#"  defp coerce_float_param!(nil, _name), do: nil

  defp coerce_float_param!(value, name) do
    case Float.parse(value) do
      {float, ""} -> float
      _ -> invalid_parameter!(name, "must be a float")
    end
  end

"#,
            );
        }

        if usage.boolean {
            helpers.push_str(
                r#"  defp coerce_boolean_param!(nil, _name), do: nil
  defp coerce_boolean_param!(true, _name), do: true
  defp coerce_boolean_param!(false, _name), do: false
  defp coerce_boolean_param!("true", _name), do: true
  defp coerce_boolean_param!("false", _name), do: false
  defp coerce_boolean_param!("1", _name), do: true
  defp coerce_boolean_param!("0", _name), do: false
  defp coerce_boolean_param!(_value, name), do: invalid_parameter!(name, "must be a boolean")

"#,
            );
        }

        if usage.date {
            helpers.push_str(
                r#"  defp coerce_date_param!(nil, _name), do: nil

  defp coerce_date_param!(value, name) do
    case Date.from_iso8601(value) do
      {:ok, date} -> date
      {:error, _reason} -> invalid_parameter!(name, "must be an ISO 8601 date")
    end
  end

"#,
            );
        }

        if usage.datetime {
            helpers.push_str(
                r#"  defp coerce_datetime_param!(nil, _name), do: nil

  defp coerce_datetime_param!(value, name) do
    case DateTime.from_iso8601(value) do
      {:ok, datetime, _offset} -> datetime
      {:error, _reason} -> invalid_parameter!(name, "must be an ISO 8601 date-time")
    end
  end

"#,
            );
        }

        if usage.enum_values {
            helpers.push_str(
                r#"  defp coerce_enum_param!(nil, _name, _allowed), do: nil

  defp coerce_enum_param!(value, name, allowed) do
    if value in allowed do
      value
    else
      invalid_parameter!(name, "must be one of: #{Enum.join(allowed, ", ")}")
    end
  end

"#,
            );
        }

        if !helpers.is_empty() {
            helpers.push_str(
                r#"  defp invalid_parameter!(name, message) do
    raise ArgumentError, "invalid parameter #{name}: #{message}"
  end

"#,
            );
        }

        helpers
    }

    /// The rest of the router module, and the module with a stub for every operation.
    fn router_and_handlers(&self) -> Result<(String, String)> {
        let module_name = self.root_module_name();
        let mut router = String::new();
        let mut handlers = String::new();
        let mut helper_usage = ElixirParamHelperUsage::default();

        handlers.push_str(&format!(
            "defmodule {module_name}.Handlers do\n  @moduledoc false\n\n  @behaviour {module_name}.Router\n\n  \
             alias Spikard.Response\n\n"
        ));

        // Two operations with the same function name would be clauses of one function.
        let mut functions = Scope::new(Language::Elixir);
        self.iter_paths(|path, method, operation| {
            let operation_id = functions
                .claim(
                    &self.generate_operation_id(path, method, operation),
                    IdentifierKind::Function,
                )
                .to_string();
            let parameters = self.route_parameters(path, method, operation)?;
            let (prelude, options) = self.route_options(&operation_id, operation, &parameters)?;
            if !prelude.is_empty() {
                router.push_str(&prelude);
            }

            router.push_str(&format!(
                "  @callback {operation_id}(Spikard.Request.t()) :: Spikard.Response.t()\n"
            ));
            let route = elixir::string_literal(&self.route_path(path));
            let handler_ref = format!("&Handlers.{operation_id}/1");
            if options.is_empty() {
                router.push_str(&format!("  {method} {route}, {handler_ref}"));
            } else {
                router.push_str(&format!(
                    "  {}({}, {}, {})",
                    method,
                    route,
                    handler_ref,
                    options.join(", ")
                ));
            }
            router.push_str("\n\n");

            self.collect_param_helper_usage(&parameters, &mut helper_usage);
            handlers.push_str(&self.handler_stub(operation, &operation_id, &parameters));
            Ok(())
        })?;

        while router.ends_with("\n\n") {
            router.pop();
        }
        router.push_str("end\n\n");
        while handlers.ends_with("\n\n") {
            handlers.pop();
        }
        handlers.push_str(&self.render_param_helpers(&helper_usage));
        handlers.push_str("end\n");
        Ok((router, handlers))
    }

    fn handler_stub(&self, operation: &Operation, operation_id: &str, parameters: &RouteParameters<'_>) -> String {
        let mut code = String::new();
        let has_body = self.request_body_schema(operation).is_some();
        let has_request_data = !parameters.list.is_empty() || has_body;
        let request_name = if has_request_data { "request" } else { "_request" };

        code.push_str(&format!(
            "  @impl true\n  @spec {operation_id}(Spikard.Request.t()) :: Spikard.Response.t()\n"
        ));
        code.push_str(&format!("  def {operation_id}({request_name}) do\n"));

        if has_request_data {
            // Two locations can have a parameter with the same name.
            let mut scope = Scope::new(Language::Elixir);
            if has_body {
                scope.reserve("body");
            }
            for parameter in &parameters.list {
                let variable = format!("_{}", scope.claim(&parameter.data.name, IdentifierKind::Variable));
                code.push_str(&self.parameter_binding(parameter, &variable));
            }

            if has_body {
                code.push_str("    _body = Spikard.Request.get_body(request)\n");
            }
            code.push('\n');
        }

        let status = operation
            .responses
            .responses
            .keys()
            .find_map(success_status)
            .unwrap_or(200);
        let schema = self
            .response_schema(operation)
            .and_then(|(_, schema)| self.resolve_schema(schema));
        if let Some(schema) = schema {
            let placeholder = self.schema_placeholder(schema, &mut PlaceholderReferences::default());
            let payload = Self::render_elixir_value(&placeholder, 3);
            code.push_str(&format!(
                "    Response.json(\n      {payload},\n      status: {status}\n    )\n"
            ));
        } else {
            code.push_str(&format!("    Response.status({status})\n"));
        }

        code.push_str("  end\n\n");
        code
    }
}

impl OpenApiGenerator for ElixirGenerator {
    fn spec(&self) -> &OpenAPI {
        &self.spec
    }

    fn registry(&self) -> &SchemaRegistry {
        &self.registry
    }

    fn generate(&self) -> Result<String> {
        let mut output = String::new();
        output.push_str(&self.generate_header());
        output.push_str(&self.generate_models()?);
        output.push_str(&self.generate_routes()?);

        Ok(ensure_trailing_newline(output))
    }

    fn generate_header(&self) -> String {
        let module_name = self.root_module_name();
        let _ = self.style;
        format!(
            "defmodule {module_name}.Router do\n  @moduledoc \"\"\"\n  Generated by Spikard OpenAPI code generator.\n\n  This router wraps the operations defined in the OpenAPI specification and\n  attaches request/response schemas for runtime validation and OpenAPI export.\n  \"\"\"\n\n  use Spikard.Router\n\n  alias {module_name}.Handlers\n\n"
        )
    }

    fn generate_models(&self) -> Result<String> {
        let mut output = String::new();

        self.iter_schemas(|name, schema| {
            let Some(type_name) = self.type_names.get(name) else {
                return Ok(());
            };

            output.push_str(&format!(
                "  @typedoc {}\n",
                elixir::string_literal(&format!("OpenAPI schema for {name}."))
            ));
            output.push_str(&format!(
                "  @type {} :: {}\n",
                type_name,
                self.schema_to_typespec(schema, false)
            ));
            output.push('\n');
            Ok(())
        })?;

        Ok(output)
    }

    fn generate_routes(&self) -> Result<String> {
        let (router, handlers) = self.router_and_handlers()?;
        Ok(format!("{router}{handlers}"))
    }
}

/// Follow `reference` through the components of one kind, whose references start with `section`. `None`
/// if it does not lead to one of them.
fn follow<'a, T>(
    mut reference: &'a str,
    section: &str,
    component: impl Fn(&str) -> Option<&'a ReferenceOr<T>>,
) -> Option<(&'a str, &'a T)> {
    let mut seen = BTreeSet::new();
    loop {
        let name = reference.strip_prefix(section)?;
        if !seen.insert(name) {
            return None;
        }
        match component(name)? {
            ReferenceOr::Item(item) => return Some((name, item)),
            ReferenceOr::Reference { reference: next } => reference = next,
        }
    }
}

/// The status to answer with for a declared one, if that is a success.
fn success_status(status: &StatusCode) -> Option<u16> {
    match status {
        StatusCode::Code(code) if (200..300).contains(code) => Some(*code),
        StatusCode::Range(2) => Some(200),
        _ => None,
    }
}

/// The JSON Pointer of a path item.
fn path_pointer(path: &str) -> String {
    format!("/paths/{}", path.replace('~', "~0").replace('/', "~1"))
}

/// The name in a segment of a path that is one placeholder. A segment such as `{a}-{b}` is not.
fn placeholder(segment: &str) -> Option<&str> {
    let name = segment.strip_prefix('{')?.strip_suffix('}')?;
    (!name.contains(['{', '}'])).then_some(name)
}

/// The name in the route of each placeholder of `path`. The runtime has the value under this name, so
/// the handler and the parameter schema use it too. A name keeps its spelling when it can.
fn route_names(path: &str) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    let mut taken = BTreeSet::new();
    for name in path.split('/').filter_map(placeholder) {
        if names.contains_key(name) {
            continue;
        }
        let word = Language::Elixir
            .word(name)
            .unwrap_or_else(|| elixir::identifier(name, IdentifierKind::Variable))
            .to_string();
        let mut route_name = word.clone();
        let mut number = 2;
        while !taken.insert(route_name.clone()) {
            route_name = format!("{word}{number}");
            number += 1;
        }
        names.insert(name.to_string(), route_name);
    }
    names
}

const fn parameter_source(parameter: &Parameter) -> &'static str {
    match parameter {
        Parameter::Path { .. } => "path",
        Parameter::Query { .. } => "query",
        Parameter::Header { .. } => "header",
        Parameter::Cookie { .. } => "cookie",
    }
}

/// The parameter schema has one entry for each name, so only the first parameter with a name keeps it.
fn refuse_shared_names(parameters: &mut [RouteParameter<'_>]) {
    let mut taken = BTreeMap::new();
    for parameter in parameters {
        if parameter.schema.is_err() {
            continue;
        }
        if let Some(source) = taken.get(&parameter.key) {
            parameter.schema = Err(format!("a {source} parameter has the same name"));
        } else {
            taken.insert(parameter.key.clone(), parameter.source);
        }
    }
}

/// Whether the text of a request can be converted to a value of `schema`.
fn is_single_value(schema: &Schema) -> bool {
    match &schema.schema_kind {
        SchemaKind::Type(kind) => !matches!(kind, Type::Array(_) | Type::Object(_)),
        SchemaKind::Any(any) => {
            any.typ.is_none()
                && any.properties.is_empty()
                && any.items.is_none()
                && any.one_of.is_empty()
                && any.all_of.is_empty()
                && any.any_of.is_empty()
                && any.not.is_none()
        }
        _ => false,
    }
}

/// Write `schema` and the schemas inside it as the runtime reads them, and add their references to
/// `references`. An example or a default value can look like a reference, so only the keywords that
/// hold schemas are followed.
fn prepare_schema(schema: &mut Value, references: &mut Vec<String>) {
    *schema = numeric_bounds(schema.take());
    let Some(keywords) = schema.as_object_mut() else {
        return;
    };
    // JSON Schema has no `nullable`. The value null is a type of its own there.
    if keywords.remove("nullable") == Some(Value::Bool(true))
        && let Some(Value::String(name)) = keywords.get("type")
    {
        let types = json!([name, "null"]);
        keywords.insert("type".to_string(), types);
    }
    for (keyword, value) in keywords {
        match (keyword.as_str(), value) {
            ("$ref", Value::String(reference)) => references.push(reference.clone()),
            ("properties", Value::Object(properties)) => {
                for property in properties.values_mut() {
                    prepare_schema(property, references);
                }
            }
            ("allOf" | "anyOf" | "oneOf", Value::Array(members)) => {
                for member in members {
                    prepare_schema(member, references);
                }
            }
            ("items" | "additionalProperties" | "not", inner) => prepare_schema(inner, references),
            _ => {}
        }
    }
}

/// `schema` with numbers for the exclusive bounds, which are flags in `OpenAPI` 3.0.
fn numeric_bounds(mut schema: Value) -> Value {
    if let Some(keywords) = schema.as_object_mut() {
        for (exclusive, bound) in [("exclusiveMinimum", "minimum"), ("exclusiveMaximum", "maximum")] {
            if keywords.remove(exclusive) == Some(Value::Bool(true))
                && let Some(limit) = keywords.remove(bound)
            {
                keywords.insert(exclusive.to_string(), limit);
            }
        }
    }
    schema
}

/// The atom of a property name. It keeps the name, because the placeholders and the runtime schemas use it.
fn property_atom(name: &str) -> String {
    let plain = name.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && name.chars().all(|next| next.is_ascii_alphanumeric() || next == '_');
    if plain {
        format!(":{name}")
    } else {
        format!(":{}", elixir::string_literal(name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openapiv3::{Info, Paths};
    use serde_json::json;
    use spikard_core::{ParameterValidator, SchemaValidator};
    use std::collections::HashMap;

    #[test]
    fn generates_elixir_module_name_from_title() {
        let generator = ElixirGenerator::new(
            OpenAPI {
                openapi: "3.1.0".to_string(),
                info: Info {
                    title: "Example Service".to_string(),
                    version: "1.0.0".to_string(),
                    ..Default::default()
                },
                paths: Paths::default(),
                ..Default::default()
            },
            ElixirDtoStyle::Typespecs,
        );

        assert_eq!(generator.root_module_name(), "ExampleServiceApi");
    }

    #[test]
    fn converts_openapi_paths_to_spikard_paths() {
        let generator = ElixirGenerator::new(OpenAPI::default(), ElixirDtoStyle::Typespecs);
        assert_eq!(
            generator.route_path("/users/{userId}/posts/{post-id}"),
            "/users/:userId/posts/:post_id"
        );
        assert_eq!(
            generator.route_path("/a/{post-id}/b/{post_id}/c/{file}.txt"),
            "/a/:post_id/b/:post_id2/c/{file}.txt"
        );
        assert_eq!(generator.route_path("/x/{a}-{b}/{c}"), "/x/{a}-{b}/:c");
    }

    /// The parameter schema of `GET /posts/{post-id}` with `parameters`.
    fn parameter_schema(parameters: &Value) -> Value {
        let spec = serde_json::from_value(json!({
            "openapi": "3.0.3",
            "info": { "title": "Posts", "version": "1.0.0" },
            "paths": {
                "/posts/{post-id}": {
                    "get": { "parameters": parameters, "responses": {} }
                }
            },
            "components": {
                "schemas": {
                    "Page": { "type": "integer", "minimum": 0, "exclusiveMinimum": true },
                    "Tag": { "type": "string", "enum": ["a", "b"] }
                }
            }
        }))
        .expect("a valid document");
        let generator = ElixirGenerator::new(spec, ElixirDtoStyle::Typespecs);
        let path = "/posts/{post-id}";
        let item = generator.spec.paths.paths[path].as_item().expect("a path item");
        let operation = item.get.as_ref().expect("an operation");
        let parameters = generator
            .route_parameters(path, "get", operation)
            .expect("the parameters are read");
        generator
            .parameter_schema(&parameters)
            .expect("a schema for the parameters")
    }

    #[test]
    fn the_runtime_accepts_the_parameter_schema() {
        let schema = parameter_schema(&json!([
            { "name": "post-id", "in": "path", "required": true, "schema": { "type": "integer" } },
            { "name": "page", "in": "query", "schema": { "$ref": "#/components/schemas/Page" } },
            { "name": "tags", "in": "query",
              "schema": { "type": "array", "items": { "$ref": "#/components/schemas/Tag" } } },
            { "name": "X-Tenant", "in": "header", "required": true, "schema": { "type": "string" } },
            { "name": "session", "in": "cookie", "schema": { "type": "string" } }
        ]));
        let validator = ParameterValidator::new(schema).expect("the runtime accepts the schema");

        let text = |name: &str, value: &str| HashMap::from([(name.to_string(), value.to_string())]);
        let read = |page: &str, tag: &str| {
            validator.validate_and_extract(
                &json!({}),
                &HashMap::from([
                    ("page".to_string(), vec![page.to_string()]),
                    ("tags".to_string(), vec!["a".to_string(), tag.to_string()]),
                ]),
                &text("post_id", "7"),
                &text("x-tenant", "acme"),
                &text("session", "s"),
            )
        };
        assert_eq!(
            read("1", "b").expect("the request is valid"),
            json!({ "post_id": 7, "page": 1, "tags": ["a", "b"], "X-Tenant": "acme", "session": "s" })
        );
        assert!(read("0", "b").is_err(), "the bound of `page` is exclusive");
        assert!(read("1", "c").is_err(), "`c` is not a `Tag`");
    }

    /// The schema for a body with `schema`, in a document with `schemas` as its components.
    fn body_schema(schema: Value, schemas: &Value) -> Result<Value, String> {
        let spec = serde_json::from_value(json!({
            "openapi": "3.0.3",
            "info": { "title": "Bodies", "version": "1.0.0" },
            "paths": {},
            "components": { "schemas": schemas }
        }))
        .expect("a valid document");
        let schema = serde_json::from_value(schema).expect("a valid schema");
        ElixirGenerator::new(spec, ElixirDtoStyle::Typespecs)
            .body_schema(&schema)
            .expect("the schema is read")
    }

    #[test]
    fn the_runtime_resolves_the_references_of_a_body_schema() {
        let schema = body_schema(
            json!({ "$ref": "#/components/schemas/Category" }),
            &json!({
                "Category": {
                    "type": "object",
                    "required": ["name"],
                    "properties": {
                        "name": { "type": "string" },
                        "rank": { "$ref": "#/components/schemas/Alias" },
                        "children": { "type": "array", "items": { "$ref": "#/components/schemas/Category" } }
                    }
                },
                "Alias": { "$ref": "#/components/schemas/Rank" },
                "Rank": { "type": "integer", "minimum": 0, "exclusiveMinimum": true },
                "Unused": { "type": "string" }
            }),
        )
        .expect("every reference is resolved");
        let embedded = schema["components"]["schemas"].as_object().expect("the components");
        let mut names: Vec<&str> = embedded.keys().map(String::as_str).collect();
        names.sort_unstable();
        assert_eq!(names, ["Alias", "Category", "Rank"]);

        let validator = SchemaValidator::new(schema).expect("the runtime accepts the schema");
        let nested = |leaf: Value| json!({ "name": "a", "children": [{ "name": "b", "children": [leaf] }] });
        validator
            .validate(&nested(json!({ "name": "c", "rank": 1 })))
            .expect("the value is valid");
        assert!(
            validator.validate(&nested(json!({ "rank": 1 }))).is_err(),
            "a nested category needs a name"
        );
        assert!(
            validator.validate(&nested(json!({ "name": "c", "rank": 0 }))).is_err(),
            "the bound of `Rank` is exclusive"
        );
    }

    #[test]
    fn a_body_schema_accepts_null_where_the_document_does() {
        let schema = body_schema(
            json!({ "$ref": "#/components/schemas/Note" }),
            &json!({
                "Note": {
                    "type": "object",
                    "properties": {
                        "text": { "type": "string", "nullable": true },
                        "tag": { "type": "string", "nullable": true, "enum": ["a", null] },
                        "title": { "type": "string" },
                        "nullable": { "type": "boolean" }
                    }
                }
            }),
        )
        .expect("every reference is resolved");
        let validator = SchemaValidator::new(schema).expect("the runtime accepts the schema");
        for valid in [
            json!({ "text": null, "tag": null }),
            json!({ "text": "t", "tag": "a", "nullable": true }),
        ] {
            validator.validate(&valid).expect("the value is valid");
        }
        for invalid in [
            json!({ "title": null }),
            json!({ "text": 1 }),
            json!({ "nullable": null }),
        ] {
            assert!(validator.validate(&invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn a_body_schema_follows_only_the_references_of_schemas() {
        let example = json!({ "$ref": "elsewhere.json" });
        let schema = json!({ "type": "object", "example": example, "properties": { "example": { "type": "string" } } });
        assert_eq!(body_schema(schema.clone(), &json!({})), Ok(schema));

        let part = json!({ "type": "array", "items": { "$ref": "#/components/schemas/Note/properties/text" } });
        let schemas = json!({ "Note": { "type": "object", "properties": { "text": { "type": "string" } } } });
        let schema = body_schema(part, &schemas).expect("a part of a component is embedded with it");
        assert_eq!(schema["components"]["schemas"], schemas);

        let outside = json!({ "type": "array", "items": example });
        assert_eq!(
            body_schema(outside, &json!({})),
            Err("the reference `elsewhere.json` does not lead to a component schema".to_string())
        );
    }

    #[test]
    fn names_that_become_the_same_identifier_are_numbered() {
        let spec = serde_json::from_value(json!({
            "openapi": "3.0.3",
            "info": { "title": "Users", "version": "1.0.0" },
            "paths": {
                "/a": { "get": { "operationId": "get-user", "responses": {} } },
                "/b": { "get": { "operationId": "get_user", "responses": {} } }
            },
            "components": { "schemas": { "User": {
                "type": "object",
                "properties": { "user-id": { "type": "string" }, "user_id": { "type": "string" } }
            } } }
        }))
        .expect("a valid document");
        let code = ElixirGenerator::new(spec, ElixirDtoStyle::Typespecs)
            .generate()
            .expect("generated code");
        for expected in [
            "def get_user(_request) do",
            "def get_user2(_request) do",
            "&Handlers.get_user2/1",
            r#"optional(:"user-id") =>"#,
            "optional(:user_id) =>",
        ] {
            assert!(code.contains(expected), "`{expected}` is not in\n{code}");
        }
    }

    #[test]
    fn a_name_in_two_locations_has_one_entry() {
        let schema = parameter_schema(&json!([
            { "name": "id", "in": "query", "required": true, "schema": { "type": "integer" } },
            { "name": "id", "in": "cookie", "schema": { "type": "string" } }
        ]));
        assert_eq!(
            schema["properties"],
            json!({ "id": { "type": "integer", "source": "query" } })
        );
        assert_eq!(schema["required"], json!(["id"]));
        ParameterValidator::new(schema).expect("the runtime accepts the schema");
    }
}
