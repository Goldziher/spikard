//! Path items, operations, parameters, bodies and responses.

use std::collections::HashSet;

use super::security::Security;
use super::{Frontend, Resolved};
use crate::error::Result;
use crate::frontend::DiagnosticKind;
use crate::frontend::document::{At, Node};
use crate::frontend::naming::{NamePool, pascal};
use crate::ir::{
    Body, Docs, Header, HttpMethod, MediaType, Operation, OperationBinding, Parameter, ParameterEncoding,
    ParameterLocation, ParameterStyle, PartEncoding, Response, ResponseCondition, Schema, Server,
};

const PATH_ITEM_KEYS: &[&str] = &["$ref", "summary", "description", "servers", "parameters"];

/// An operation before it is lowered.
struct Route<'a> {
    method: HttpMethod,
    path: &'a str,
    at: At<'a>,
    /// The path item, whose parameters, servers and documentation the operation inherits.
    item: At<'a>,
    id: String,
    declared_id: bool,
}

impl<'a> Frontend<'a> {
    pub(super) fn operations(&mut self, security: &Security) -> Result<Vec<Operation>> {
        self.routes()?
            .iter()
            .map(|route| self.operation(route, security))
            .collect()
    }

    /// Every operation with its identifier. Declared identifiers are collected first, so that a
    /// derived one never takes a name that appears later in the document.
    fn routes(&mut self) -> Result<Vec<Route<'a>>> {
        let mut routes = Vec::new();
        let mut declared = HashSet::new();
        let mut names = NamePool::default();
        for (path, entry) in self.root.entries_of("paths")? {
            if path.starts_with("x-") {
                continue;
            }
            if !path.starts_with('/') {
                return Err(entry.invalid("a path must start with `/`"));
            }
            let Some(Resolved { at: item, .. }) = self.follow(&entry, &["$ref"])? else {
                continue;
            };
            for (key, at) in item.entries()? {
                let Some(method) = HttpMethod::from_key(key) else {
                    continue;
                };
                at.expect_object()?;
                let id = at.opt_string("operationId")?;
                if let Some(id) = &id {
                    if !declared.insert(id.clone()) {
                        return Err(at.invalid(format!("the operationId `{id}` is used more than once")));
                    }
                    names.reserve(id);
                }
                routes.push(Route {
                    method,
                    path,
                    at,
                    item: item.clone(),
                    declared_id: id.is_some(),
                    id: id.unwrap_or_default(),
                });
            }
            self.check_path_item(&item);
        }
        for route in routes.iter_mut().filter(|route| !route.declared_id) {
            let derived = format!("{} {}", route.method.as_str().to_ascii_lowercase(), route.path);
            route.id = names.claim(&pascal(&derived));
        }
        Ok(routes)
    }

    fn check_path_item(&mut self, item: &At<'a>) {
        let Node::Object(entries) = item.node else {
            return;
        };
        let methods: Vec<_> = entries
            .keys()
            .map(String::as_str)
            .filter(|key| HttpMethod::from_key(key).is_some())
            .collect();
        self.schemas
            .report_keys_except(item, &[PATH_ITEM_KEYS, methods.as_slice()], "path item key");
    }

    fn operation(&mut self, route: &Route<'a>, security: &Security) -> Result<Operation> {
        let at = &route.at;
        self.schemas.report_keys_except(
            at,
            &[&[
                "tags",
                "summary",
                "description",
                "externalDocs",
                "operationId",
                "parameters",
                "requestBody",
                "responses",
                "deprecated",
                "security",
                "servers",
            ]],
            "operation key",
        );
        let hint = pascal(&route.id);
        let parameters = self.parameters(route, &hint)?;
        self.check_path_template(route, &parameters);
        Ok(Operation {
            id: route.id.clone(),
            declared_id: route.declared_id,
            binding: OperationBinding::Http {
                method: route.method,
                path: route.path.to_owned(),
            },
            pointer: at.pointer.clone(),
            docs: self.operation_docs(route)?,
            tags: at.strings_of("tags")?,
            parameters,
            request_body: self.request_body(at, &hint)?,
            responses: self.responses(at, &hint)?,
            security: security.effective(at)?,
            servers: self.operation_servers(route)?,
        })
    }

    fn operation_docs(&mut self, route: &Route<'a>) -> Result<Docs> {
        let inherited = |key: &str| {
            route
                .at
                .opt_string(key)?
                .map_or_else(|| route.item.opt_string(key), |text| Ok(Some(text)))
        };
        Ok(Docs {
            title: None,
            summary: inherited("summary")?,
            description: inherited("description")?,
            deprecated: route.at.flag("deprecated")?,
            examples: Vec::new(),
            external_docs: self.schemas.external_docs(&route.at)?,
        })
    }

    fn operation_servers(&mut self, route: &Route<'a>) -> Result<Vec<Server>> {
        let owner = if route.at.has("servers") {
            &route.at
        } else {
            &route.item
        };
        self.servers_of(owner)
    }

    /// The parameters of the path item, with the operation's own replacing those of the same name
    /// and location.
    fn parameters(&mut self, route: &Route<'a>, hint: &str) -> Result<Vec<Parameter>> {
        // A parameter of the path item is shared by its operations, so the path names its types.
        let mut parameters = self.parameter_list(&route.item, &pascal(route.path))?;
        for own in self.parameter_list(&route.at, hint)? {
            let inherited = parameters
                .iter_mut()
                .find(|other| other.name == own.name && other.location == own.location);
            match inherited {
                Some(inherited) => *inherited = own,
                None => parameters.push(own),
            }
        }
        Ok(parameters)
    }

    fn parameter_list(&mut self, owner: &At<'a>, hint: &str) -> Result<Vec<Parameter>> {
        let mut parameters: Vec<Parameter> = Vec::new();
        for entry in owner.items_of("parameters")? {
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            let parameter = self.parameter(&resolved, hint)?;
            if parameters
                .iter()
                .any(|other| other.name == parameter.name && other.location == parameter.location)
            {
                return Err(entry.invalid(format!("the parameter `{}` is declared twice", parameter.name)));
            }
            parameters.push(parameter);
        }
        Ok(parameters)
    }

    fn parameter(&mut self, resolved: &Resolved<'a>, hint: &str) -> Result<Parameter> {
        let at = &resolved.at;
        self.schemas.report_keys_except(
            at,
            &[&[
                "name",
                "in",
                "description",
                "required",
                "deprecated",
                "allowEmptyValue",
                "style",
                "explode",
                "allowReserved",
                "schema",
                "example",
                "examples",
                "content",
            ]],
            "parameter key",
        );
        let name = at.required_string("name")?;
        let location = parameter_location(&at.required("in")?)?;
        let mut required = at.flag("required")?;
        if location == ParameterLocation::Path && !required {
            self.schemas.diagnostics.push(
                DiagnosticKind::Conflict,
                at.pointer.clone(),
                format!("the path parameter `{name}` is not marked required; it was treated as required"),
            );
            required = true;
        }
        let schema_name = type_hint(resolved, || format!("{hint}{}", pascal(&name)));
        let (schema, encoding) = self.parameter_value(at, location, &schema_name)?;
        Ok(Parameter {
            schema,
            encoding,
            docs: self.described_docs(resolved)?,
            name,
            location,
            required,
        })
    }

    /// A parameter has either `schema` with a style or `content` with one media type.
    fn parameter_value(
        &mut self,
        at: &At<'a>,
        location: ParameterLocation,
        hint: &str,
    ) -> Result<(Schema, ParameterEncoding)> {
        if let Some((content_type, schema)) = self.single_content(at, hint)? {
            return Ok((schema, ParameterEncoding::Content { content_type }));
        }
        let style = match at.get("style") {
            Some(style) => parameter_style(&style)?,
            None => match location {
                ParameterLocation::Query | ParameterLocation::Cookie => ParameterStyle::Form,
                ParameterLocation::Path | ParameterLocation::Header | ParameterLocation::RpcParams => {
                    ParameterStyle::Simple
                }
            },
        };
        let encoding = ParameterEncoding::Styled {
            style,
            explode: at.opt_bool("explode")?.unwrap_or(style == ParameterStyle::Form),
            allow_reserved: at.flag("allowReserved")?,
            allow_empty_value: at.flag("allowEmptyValue")?,
        };
        Ok((self.schemas.lower(&at.required("schema")?, hint)?, encoding))
    }

    /// The media type and schema of a parameter or header that uses `content`.
    fn single_content(&mut self, at: &At<'a>, hint: &str) -> Result<Option<(String, Schema)>> {
        let Some(content) = at.get("content") else {
            return Ok(None);
        };
        if at.has("schema") {
            return Err(at.invalid("`schema` and `content` exclude each other"));
        }
        let entries = content.entries()?;
        let [(content_type, media_type)] = entries.as_slice() else {
            return Err(content.invalid("expected exactly one media type"));
        };
        self.schemas.report_keys_except(
            media_type,
            &[&["schema"]],
            "key in the content of a parameter or header",
        );
        let schema = self.schemas.lower(&media_type.required("schema")?, hint)?;
        Ok(Some(((*content_type).to_owned(), schema)))
    }

    /// Report placeholders without a parameter, and path parameters without a placeholder.
    fn check_path_template(&mut self, route: &Route<'a>, parameters: &[Parameter]) {
        let placeholders: Vec<_> = route
            .path
            .split('{')
            .skip(1)
            .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
            .collect();
        let declared: Vec<_> = parameters
            .iter()
            .filter(|parameter| parameter.location == ParameterLocation::Path)
            .map(|parameter| parameter.name.as_str())
            .collect();
        for name in placeholders.iter().filter(|name| !declared.contains(name)) {
            self.schemas.diagnostics.push(
                DiagnosticKind::Conflict,
                route.at.pointer.clone(),
                format!("the path placeholder `{name}` has no parameter"),
            );
        }
        for name in declared.iter().filter(|name| !placeholders.contains(name)) {
            self.schemas.diagnostics.push(
                DiagnosticKind::Conflict,
                route.at.pointer.clone(),
                format!("the path parameter `{name}` has no placeholder in the path"),
            );
        }
    }

    fn request_body(&mut self, operation: &At<'a>, hint: &str) -> Result<Option<Body>> {
        let Some(entry) = operation.get("requestBody") else {
            return Ok(None);
        };
        let Some(resolved) = self.resolve(&entry)? else {
            return Ok(None);
        };
        let at = &resolved.at;
        self.schemas
            .report_keys_except(at, &[&["description", "content", "required"]], "request body key");
        at.required("content")?;
        let hint = type_hint(&resolved, || format!("{hint}Request"));
        Ok(Some(Body {
            required: at.flag("required")?,
            description: resolved.description()?,
            content: self.content(at, &hint)?,
        }))
    }

    fn responses(&mut self, operation: &At<'a>, hint: &str) -> Result<Vec<Response>> {
        let mut responses = Vec::new();
        for (key, entry) in operation.entries_of("responses")? {
            if key.starts_with("x-") {
                continue;
            }
            let condition = response_condition(key).ok_or_else(|| {
                entry.invalid(format!(
                    "`{key}` is not a status code, a class such as `4XX` or `default`"
                ))
            })?;
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            let at = &resolved.at;
            self.schemas
                .report_keys_except(at, &[&["description", "headers", "content"]], "response key");
            let hint = type_hint(&resolved, || format!("{hint}Response{}", pascal(key)));
            responses.push(Response {
                condition,
                description: resolved.description()?,
                headers: self.headers(at, &hint)?,
                content: self.content(at, &hint)?,
            });
        }
        Ok(responses)
    }

    fn headers(&mut self, owner: &At<'a>, hint: &str) -> Result<Vec<Header>> {
        let mut headers = Vec::new();
        for (name, entry) in owner.entries_of("headers")? {
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            let at = &resolved.at;
            self.schemas.report_keys_except(
                at,
                &[&[
                    "description",
                    "required",
                    "deprecated",
                    "schema",
                    "example",
                    "examples",
                    "content",
                ]],
                "header key",
            );
            let hint = type_hint(&resolved, || format!("{hint}{}", pascal(name)));
            let (content_type, schema) = match self.single_content(at, &hint)? {
                Some((content_type, schema)) => (Some(content_type), schema),
                None => (None, self.schemas.lower(&at.required("schema")?, &hint)?),
            };
            headers.push(Header {
                name: name.to_owned(),
                required: at.flag("required")?,
                content_type,
                schema,
                docs: self.described_docs(&resolved)?,
            });
        }
        Ok(headers)
    }

    fn content(&mut self, owner: &At<'a>, hint: &str) -> Result<Vec<MediaType>> {
        owner
            .entries_of("content")?
            .into_iter()
            .map(|(content_type, at)| {
                at.expect_object()?;
                self.schemas.report_keys_except(
                    &at,
                    &[&["schema", "example", "examples", "encoding"]],
                    "media type key",
                );
                Ok(MediaType {
                    content_type: content_type.to_owned(),
                    pointer: at.pointer.clone(),
                    schema: at
                        .get("schema")
                        .map(|schema| self.schemas.lower(&schema, hint))
                        .transpose()?,
                    parts: self.parts(&at)?,
                    docs: Docs {
                        examples: self.examples(&at)?,
                        ..Docs::default()
                    },
                })
            })
            .collect()
    }

    fn parts(&mut self, media_type: &At<'a>) -> Result<Vec<PartEncoding>> {
        media_type
            .entries_of("encoding")?
            .into_iter()
            .map(|(field, at)| {
                at.expect_object()?;
                self.schemas.report_keys_except(
                    &at,
                    &[&["contentType", "style", "explode", "allowReserved"]],
                    "encoding key",
                );
                Ok(PartEncoding {
                    field: field.to_owned(),
                    content_type: at.opt_string("contentType")?,
                    style: at.get("style").map(|style| parameter_style(&style)).transpose()?,
                    explode: at.opt_bool("explode")?,
                    allow_reserved: at.flag("allowReserved")?,
                })
            })
            .collect()
    }

    /// The documentation of a parameter or header.
    fn described_docs(&mut self, resolved: &Resolved<'a>) -> Result<Docs> {
        let at = &resolved.at;
        Ok(Docs {
            description: resolved.description()?,
            deprecated: at.flag("deprecated")?,
            examples: self.examples(at)?,
            ..Docs::default()
        })
    }

    /// The values of `example` and the named `examples`.
    fn examples(&mut self, at: &At<'a>) -> Result<Vec<serde_json::Value>> {
        let mut values: Vec<_> = at.get("example").iter().map(|value| value.node.to_value()).collect();
        for (_, entry) in at.entries_of("examples")? {
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            self.schemas
                .report_keys_except(&resolved.at, &[&["summary", "description", "value"]], "example key");
            values.extend(resolved.at.get("value").map(|value| value.node.to_value()));
        }
        Ok(values)
    }
}

/// The name of types defined inside a reusable object: its component, or `inline` when it is
/// written in place.
fn type_hint(resolved: &Resolved<'_>, inline: impl FnOnce() -> String) -> String {
    resolved.component.as_deref().map_or_else(inline, pascal)
}

fn parameter_location(at: &At<'_>) -> Result<ParameterLocation> {
    match at.string()? {
        "path" => Ok(ParameterLocation::Path),
        "query" => Ok(ParameterLocation::Query),
        "header" => Ok(ParameterLocation::Header),
        "cookie" => Ok(ParameterLocation::Cookie),
        other => Err(at.invalid(format!("unknown parameter location `{other}`"))),
    }
}

fn parameter_style(at: &At<'_>) -> Result<ParameterStyle> {
    match at.string()? {
        "matrix" => Ok(ParameterStyle::Matrix),
        "label" => Ok(ParameterStyle::Label),
        "form" => Ok(ParameterStyle::Form),
        "simple" => Ok(ParameterStyle::Simple),
        "spaceDelimited" => Ok(ParameterStyle::SpaceDelimited),
        "pipeDelimited" => Ok(ParameterStyle::PipeDelimited),
        "deepObject" => Ok(ParameterStyle::DeepObject),
        other => Err(at.invalid(format!("unknown parameter style `{other}`"))),
    }
}

/// Parse a key of `responses`: `default`, a class such as `4XX`, or a status code.
fn response_condition(key: &str) -> Option<ResponseCondition> {
    const CODES: std::ops::RangeInclusive<u16> = 100..=599;
    const CLASSES: std::ops::RangeInclusive<u16> = 1..=5;
    if key == "default" {
        return Some(ResponseCondition::Default);
    }
    // `parse` accepts a sign, which a status code does not have.
    if key.len() != 3 || !key.starts_with(|first: char| first.is_ascii_digit()) {
        return None;
    }
    if let Some(class) = key.strip_suffix("XX") {
        let class = class.parse::<u16>().ok().filter(|class| CLASSES.contains(class))?;
        return Some(ResponseCondition::StatusClass { class });
    }
    let code = key.parse::<u16>().ok().filter(|code| CODES.contains(code))?;
    Some(ResponseCondition::Status { code })
}
