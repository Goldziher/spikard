//! What the templates of the client and of its tests read.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

use super::sample::Sampler;
use super::view::{Builder, Expression, Site, documentation, json, location};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::ir::{
    HttpMethod, MediaType, Operation, OperationBinding, Parameter, ParameterLocation, Response, ResponseCondition,
    Schema,
};

/// Functions of the generated client and its tests that are not operations.
const RESERVED_FUNCTIONS: [&str; 6] = ["connect", "constructor", "new", "sample", "with_header", "with_query"];

/// Refusals that depend on the stored data: a test cannot know whether a resource exists.
const DATA_DEPENDENT: [u16; 3] = [404, 409, 410];

#[derive(Default, Serialize)]
pub(super) struct ClientView {
    operations: Vec<CallView>,
    /// What the imports depend on:
    ///
    /// - `models`: a type of the models is named
    /// - `model_schemas`: an answer is checked against a schema of the models
    /// - `inline_schemas`: an answer is checked against a schema that is written in place
    /// - `path`: a path has a parameter
    /// - `tests`, `inputs`, `samples`: there is a test, one with an input and one with a value
    uses: BTreeSet<&'static str>,
}

#[derive(Serialize)]
struct CallView {
    name: Escaped,
    id: String,
    /// In upper case.
    method: Option<Escaped>,
    docs: Option<String>,
    input_name: Escaped,
    response_name: Escaped,
    path: Vec<SegmentView>,
    /// The parameters, then the body.
    members: Vec<MemberView>,
    /// Whether every member can be left out.
    is_optional: bool,
    /// The `Accept` header.
    accept: Option<String>,
    /// Those with a status, then the classes, then the default.
    responses: Vec<ResponseView>,
    has_default: bool,
    is_tested: bool,
    /// The refusals a test accepts beside success. `None` for every one, because the document has no
    /// success.
    refusals: Option<Vec<u16>>,
}

/// A part of a path.
#[derive(Serialize)]
struct SegmentView {
    /// The text, or the name of the parameter on the wire.
    text: String,
    /// The member that holds the parameter.
    name: Option<Escaped>,
}

/// A member of the input of an operation.
#[derive(Serialize)]
struct MemberView {
    name: Escaped,
    /// The name of a parameter, or the media type of the body.
    wire: String,
    /// `path`, `query`, `header`, `cookie` or `body`.
    location: &'static str,
    /// The function of the client that adds a parameter to a request.
    setter: Option<Escaped>,
    required: bool,
    ty: Expression,
    docs: Option<String>,
    /// The value in the test. An optional member has none.
    sample: Option<SampleView>,
}

#[derive(Serialize)]
struct SampleView {
    value: Value,
    json: String,
    is_scalar: bool,
}

#[derive(Serialize)]
struct ResponseView {
    name: Escaped,
    /// `200`, `4XX` or `default`.
    label: String,
    /// `status`, `class` or `default`.
    kind: &'static str,
    /// The range of statuses. A single status is its own range.
    first: u16,
    last: u16,
    /// `json`, `bytes` or `none`.
    body: &'static str,
    ty: Option<Expression>,
    docs: Option<String>,
}

impl From<Value> for SampleView {
    fn from(value: Value) -> Self {
        Self {
            json: value.to_string(),
            is_scalar: !(value.is_array() || value.is_object()),
            value,
        }
    }
}

impl<'a> Builder<'a, '_> {
    /// The operations that a client can call.
    ///
    /// Limits that a type in the client does not state are not reported: the server checks a request,
    /// and the diagnostics of the handlers name the limits of their bodies.
    pub(super) fn client(&mut self) -> ClientView {
        let mut functions = Scope::new(self.profile.language);
        for name in RESERVED_FUNCTIONS {
            functions.reserve(name);
        }
        let mut types = Scope::new(self.profile.language);
        types.reserve("Response");
        let mut view = ClientView::default();
        let outer = std::mem::take(&mut self.uses);
        let api = self.api;
        for operation in &api.operations {
            let OperationBinding::Http { method, path } = &operation.binding else {
                continue;
            };
            if !self.profile.support.methods.contains(method) {
                continue;
            }
            match self.call(operation, *method, path, &mut functions, &mut types) {
                Ok(call) => view.operations.push(call),
                Err(reason) => {
                    self.unsupported(
                        &operation.pointer,
                        format!("the client cannot call this operation: {reason}"),
                    );
                }
            }
        }
        if std::mem::replace(&mut self.uses, outer).contains("named") {
            view.uses.insert("models");
        }
        view.collect_uses();
        view
    }

    fn call(
        &mut self,
        operation: &'a Operation,
        method: HttpMethod,
        path: &str,
        functions: &mut Scope,
        types: &mut Scope,
    ) -> Result<CallView, String> {
        let mut members = self.client_parameters(operation)?;
        let path = segments(path, &members)?;
        members.extend(self.client_body(operation, method)?);
        let responses = self.client_responses(operation, method);
        let is_success = |response: &ResponseView| response.kind == "default" || (200..400).contains(&response.first);
        let missing = members.iter().find(|member| member.required && member.sample.is_none());
        if let Some(member) = missing {
            self.unsupported(
                &operation.pointer,
                format!(
                    "the test scaffold does not call this operation: no value for the {} `{}` could be derived, so \
                     the document needs an example",
                    member.location, member.wire
                ),
            );
        }
        Ok(CallView {
            name: functions.claim(&operation.id, IdentifierKind::Function),
            id: operation.id.clone(),
            method: self.profile.language.word(method.as_str()),
            docs: documentation(&operation.docs, None),
            input_name: types.claim(&format!("{} input", operation.id), IdentifierKind::Type),
            response_name: types.claim(&format!("{} response", operation.id), IdentifierKind::Type),
            path,
            is_optional: members.iter().all(|member| !member.required),
            accept: accepted_types(&operation.responses),
            has_default: responses.iter().any(|response| response.kind == "default"),
            is_tested: missing.is_none(),
            refusals: responses.iter().any(is_success).then(|| {
                let statuses = responses.iter().filter(|response| response.kind == "status");
                let statuses = statuses.map(|response| response.first);
                statuses.filter(|status| DATA_DEPENDENT.contains(status)).collect()
            }),
            members,
            responses,
        })
    }

    fn client_parameters(&mut self, operation: &'a Operation) -> Result<Vec<MemberView>, String> {
        let mut names = Scope::new(self.profile.language);
        names.reserve("body");
        let mut seen = HashSet::new();
        let mut members = Vec::new();
        for parameter in &operation.parameters {
            // The handlers do not receive these either, and their diagnostics say so.
            if self.check_encoding(parameter).is_err() || !seen.insert(parameter.name.as_str()) {
                if parameter.required {
                    return Err(format!("it has no form for the parameter `{}`", parameter.name));
                }
                continue;
            }
            let location = location(parameter.location);
            let sample = parameter
                .required
                .then(|| Sampler::new(self.api).parameter(parameter, |value| is_sendable(parameter, value)))
                .flatten();
            members.push(MemberView {
                name: names.claim(&parameter.name, IdentifierKind::Variable),
                wire: parameter.name.clone(),
                location,
                setter: self.profile.language.word(location),
                required: parameter.required,
                ty: self.client_type(&parameter.schema, &operation.pointer),
                docs: documentation(&parameter.docs, parameter.schema.facets.default.as_ref()),
                sample: sample.map(SampleView::from),
            });
        }
        Ok(members)
    }

    fn client_body(&mut self, operation: &'a Operation, method: HttpMethod) -> Result<Option<MemberView>, String> {
        let Some(body) = &operation.request_body else {
            return Ok(None);
        };
        // `fetch` refuses a body for these.
        let bodiless =
            self.profile.language == Language::TypeScript && matches!(method, HttpMethod::Get | HttpMethod::Head);
        let content = json(&body.content).filter(|(media_type, _)| is_header_value(&media_type.content_type));
        let Some((media_type, schema)) = content.filter(|_| !bodiless) else {
            return if body.required {
                Err("it cannot send the body".to_owned())
            } else {
                Ok(None)
            };
        };
        let sample = body
            .required
            .then(|| Sampler::new(self.api).body(media_type, schema))
            .flatten();
        Ok(Some(MemberView {
            name: self.profile.language.identifier("body", IdentifierKind::Variable),
            wire: media_type.content_type.clone(),
            location: "body",
            setter: None,
            required: body.required,
            ty: self.client_type(schema, &media_type.pointer),
            docs: body.description.clone(),
            sample: sample.map(SampleView::from),
        }))
    }

    fn client_responses(&mut self, operation: &'a Operation, method: HttpMethod) -> Vec<ResponseView> {
        let mut names = Scope::new(self.profile.language);
        let mut views: Vec<ResponseView> = operation
            .responses
            .iter()
            .filter_map(|response| {
                let (label, kind, first, last) = match response.condition {
                    ResponseCondition::Status { code } => (code.to_string(), "status", code, code),
                    ResponseCondition::StatusClass { class } => {
                        (format!("{class}XX"), "class", class * 100, class * 100 + 99)
                    }
                    ResponseCondition::Default => ("default".to_owned(), "default", 0, u16::MAX),
                    ResponseCondition::RpcResult { .. } | ResponseCondition::RpcError { .. } => return None,
                };
                let name = if kind == "default" {
                    label.clone()
                } else {
                    format!("status {}", label.to_lowercase())
                };
                // These have no body, whatever the document says.
                let empty = method == HttpMethod::Head || last < 200 || [204, 205, 304].contains(&first);
                let schema = json(&response.content).filter(|_| !empty);
                Some(ResponseView {
                    name: names.claim(&name, IdentifierKind::Variant),
                    label,
                    kind,
                    first,
                    last,
                    body: match schema {
                        Some(_) => "json",
                        None if empty || response.content.is_empty() => "none",
                        None => "bytes",
                    },
                    ty: schema.map(|(media_type, schema)| self.client_type(schema, &media_type.pointer)),
                    docs: response.description.clone(),
                })
            })
            .collect();
        if views.is_empty() {
            views.push(undocumented(&mut names));
        }
        views.sort_by_key(|view| (view.last - view.first, view.first));
        views
    }

    /// A type without the diagnostics for it. See [`Self::client`].
    fn client_type(&mut self, schema: &'a Schema, pointer: &str) -> Expression {
        let reported = std::mem::take(self.diagnostics);
        let expression = self.expression(schema, Site::operation(pointer));
        *self.diagnostics = reported;
        expression
    }
}

impl ClientView {
    fn collect_uses(&mut self) {
        for call in &self.operations {
            for ty in call.responses.iter().filter_map(|response| response.ty.as_ref()) {
                if ty.kind != "named" {
                    self.uses.insert("inline_schemas");
                }
                if ty.names_model() {
                    self.uses.insert("model_schemas");
                }
            }
            if call.path.iter().any(|segment| segment.name.is_some()) {
                self.uses.insert("path");
            }
            if call.is_tested {
                self.uses.insert("tests");
                if !call.members.is_empty() {
                    self.uses.insert("inputs");
                }
                if call.members.iter().any(|member| member.sample.is_some()) {
                    self.uses.insert("samples");
                }
            }
        }
    }
}

/// Stands for every answer of an operation whose document has no response.
fn undocumented(names: &mut Scope) -> ResponseView {
    ResponseView {
        name: names.claim("default", IdentifierKind::Variant),
        label: "default".to_owned(),
        kind: "default",
        first: 0,
        last: u16::MAX,
        body: "none",
        ty: None,
        docs: None,
    }
}

/// `path` as text and parameters.
fn segments(path: &str, members: &[MemberView]) -> Result<Vec<SegmentView>, String> {
    let mut segments = Vec::new();
    let mut rest = path;
    while let Some((text, (name, after))) = rest
        .split_once('{')
        .and_then(|(text, rest)| Some((text, rest.split_once('}')?)))
    {
        let member = members
            .iter()
            .find(|member| member.location == "path" && member.wire == name)
            .ok_or_else(|| format!("the path placeholder `{name}` has no parameter"))?;
        segments.push(literal_segment(text));
        segments.push(SegmentView {
            text: name.to_owned(),
            name: Some(member.name.clone()),
        });
        rest = after;
    }
    segments.push(literal_segment(rest));
    segments.retain(|segment| segment.name.is_some() || !segment.text.is_empty());
    Ok(segments)
}

/// Text of a path, with an escape for every character that a URL cannot hold there.
fn literal_segment(text: &str) -> SegmentView {
    let mut escaped = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_graphic() && !b"\"#<>?[\\]^`{|}".contains(&byte) {
            escaped.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(escaped, "%{byte:02X}");
        }
    }
    SegmentView {
        text: escaped,
        name: None,
    }
}

/// Whether a request can carry `value` as this parameter.
fn is_sendable(parameter: &Parameter, value: &Value) -> bool {
    let is_text = |text: &str| match parameter.location {
        ParameterLocation::Path => !(["", ".", ".."].contains(&text) || text.contains('/')),
        ParameterLocation::Cookie => text
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && !b"\",;\\".contains(&byte)),
        ParameterLocation::Header => !text.is_empty() && is_header_value(text),
        ParameterLocation::Query | ParameterLocation::RpcParams => true,
    };
    match value {
        Value::Null | Value::Object(_) => false,
        Value::Array(items) => !items.is_empty() && items.iter().all(|item| !(item.is_array() || item.is_object())),
        Value::String(text) => is_text(text),
        Value::Bool(_) | Value::Number(_) => true,
    }
}

fn is_header_value(text: &str) -> bool {
    text.bytes().all(|byte| byte.is_ascii_graphic() || byte == b' ')
}

/// The media types of the responses, once each.
fn accepted_types(responses: &[Response]) -> Option<String> {
    let mut types: Vec<&str> = Vec::new();
    for MediaType { content_type, .. } in responses.iter().flat_map(|response| &response.content) {
        if is_header_value(content_type) && !types.contains(&content_type.as_str()) {
            types.push(content_type);
        }
    }
    (!types.is_empty()).then(|| types.join(", "))
}
