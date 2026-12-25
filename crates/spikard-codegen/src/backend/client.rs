//! What the templates of the client and of its tests read.

use std::collections::{BTreeSet, HashSet};
use std::fmt::Write as _;

use serde::Serialize;
use serde_json::Value;

use super::sample::Sampler;
use super::security::{Checks, Header};
use super::view::{Builder, Expression, OperationView, Site, documentation, json, location};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::ir::{
    HttpMethod, MediaType, Operation, OperationBinding, Parameter, ParameterLocation, Response, ResponseCondition,
    Schema,
};

/// Functions of a Rust client and its tests that are not operations.
const RUST_FUNCTIONS: [&str; 6] = ["connect", "new", "sample", "send", "with_header", "with_query"];

/// Names that the annotations and the bodies of the methods of a Python client use. A method or a
/// parameter with one of these would hide it.
const PYTHON_NAMES: [&str; 11] = [
    "answer", "bool", "bytes", "dict", "dt", "float", "int", "list", "models", "msgspec", "str",
];

/// The private methods of a Ruby client.
const RUBY_METHODS: [&str; 6] = ["cookie", "decode", "exchange", "perform", "segment", "texts"];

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
    /// - `accept`: a request has an `Accept` header
    /// - `bodies`: a request has a body
    /// - `credentials`: there is a test with credentials
    /// - `answers`: an answer has a body in JSON
    /// - `statuses`: an answer has a single status
    uses: BTreeSet<&'static str>,
    /// The kinds of the types that the client names, and `limits`.
    types: BTreeSet<&'static str>,
    /// The same for the values in the tests that are not written as a literal.
    sample_types: BTreeSet<&'static str>,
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
    /// The headers with the credentials that the test sends.
    credentials: Vec<Header>,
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
    /// Whether it is a value of its type as it is, unlike the text of a date.
    is_literal: bool,
}

#[derive(Serialize)]
struct ResponseView {
    name: Escaped,
    /// The class of the answer, in a language that has one for every response.
    type_name: Option<Escaped>,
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

impl SampleView {
    fn new(value: Value, ty: &Expression) -> Self {
        let is_scalar = !(value.is_array() || value.is_object());
        let is_text = value.is_string() && !matches!(ty.kind, "any" | "literal" | "string");
        Self {
            json: value.to_string(),
            is_scalar,
            is_literal: is_scalar && !is_text,
            value,
        }
    }
}

impl<'a> Builder<'a, '_> {
    /// The operations that a client can call.
    ///
    /// Limits that a type in the client does not state are not reported: the server checks a request,
    /// and the diagnostics of the handlers name the limits of their bodies.
    ///
    /// `views` holds the same operations as the handlers have them.
    pub(super) fn client(&mut self, views: &[OperationView]) -> ClientView {
        let mut functions = Scope::new(self.profile.language);
        for name in self.reserved_functions() {
            functions.reserve(name);
        }
        let mut types = Scope::new(self.profile.language);
        types.reserve("Response");
        let mut view = ClientView::default();
        let outer = std::mem::take(&mut self.uses);
        let profile = self.profile;
        let supported = self
            .api
            .operations
            .iter()
            .filter_map(|operation| match &operation.binding {
                OperationBinding::Http { method, path } if profile.support.methods.contains(method) => {
                    Some((operation, *method, path))
                }
                _ => None,
            });
        for ((operation, method, path), handler) in supported.zip(views) {
            match self.call(operation, method, path, &handler.security, &mut functions, &mut types) {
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

    const fn reserved_functions(&self) -> &'static [&'static str] {
        match self.profile.language {
            Language::Python => &PYTHON_NAMES,
            Language::Ruby => &RUBY_METHODS,
            Language::Rust => &RUST_FUNCTIONS,
            // The private members have names of their own, and `constructor` is a reserved word.
            _ => &[],
        }
    }

    fn call(
        &mut self,
        operation: &'a Operation,
        method: HttpMethod,
        path: &str,
        checks: &Checks,
        functions: &mut Scope,
        types: &mut Scope,
    ) -> Result<CallView, String> {
        let mut members = self.client_parameters(operation)?;
        let path = segments(path, &members)?;
        members.extend(self.client_body(operation, method)?);
        let responses = self.client_responses(operation, method, types);
        let is_success = |response: &ResponseView| response.kind == "default" || (200..400).contains(&response.first);
        let credentials = checks.sample_headers();
        for member in members.iter_mut().filter(|member| member.location == "header") {
            // A document can declare the header of a scheme as a parameter as well.
            let mut headers = credentials.iter().flatten();
            let header = headers.find(|header| header.name.eq_ignore_ascii_case(&member.wire));
            if let Some(header) = header.filter(|_| member.required) {
                member.sample = Some(SampleView::new(Value::String(header.value.clone()), &member.ty));
            }
        }
        let missing = members.iter().find(|member| member.required && member.sample.is_none());
        let obstacle = missing
            .map(|member| {
                format!(
                    "no value for the {} `{}` could be derived, so the document needs an example",
                    member.location, member.wire
                )
            })
            .or_else(|| {
                let is_refused = credentials.is_none();
                is_refused.then(|| "a function in your handlers checks its credentials".to_owned())
            });
        if let Some(reason) = &obstacle {
            self.unsupported(
                &operation.pointer,
                format!("the test scaffold does not call this operation: {reason}"),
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
            is_tested: obstacle.is_none(),
            credentials: credentials.unwrap_or_default(),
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
        let reserved: &[&str] = match self.profile.language {
            Language::Python => &PYTHON_NAMES,
            Language::Ruby => &["answer"],
            _ => &[],
        };
        for name in reserved {
            names.reserve(name);
        }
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
            let ty = self.client_type(&parameter.schema, &operation.pointer);
            members.push(MemberView {
                name: names.claim(&parameter.name, IdentifierKind::Variable),
                wire: parameter.name.clone(),
                location,
                setter: self.profile.language.word(location),
                required: parameter.required,
                sample: sample.map(|value| SampleView::new(value, &ty)),
                ty,
                docs: documentation(&parameter.docs, parameter.schema.facets.default.as_ref()),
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
        let ty = self.client_type(schema, &media_type.pointer);
        Ok(Some(MemberView {
            name: self.profile.language.identifier("body", IdentifierKind::Variable),
            wire: media_type.content_type.clone(),
            location: "body",
            setter: None,
            required: body.required,
            sample: sample.map(|value| SampleView::new(value, &ty)),
            ty,
            docs: body.description.clone(),
        }))
    }

    fn client_responses(
        &mut self,
        operation: &'a Operation,
        method: HttpMethod,
        types: &mut Scope,
    ) -> Vec<ResponseView> {
        let mut names = Scope::new(self.profile.language);
        let has_types = matches!(self.profile.language, Language::Python | Language::Ruby);
        let mut type_name =
            |name: &str| has_types.then(|| types.claim(&format!("{} {name}", operation.id), IdentifierKind::Type));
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
                    type_name: type_name(&name),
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
            views.push(undocumented(&mut names, type_name("default")));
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
            for member in &call.members {
                member.ty.collect_kinds(&mut self.types);
                if member.location == "body" {
                    self.uses.insert("bodies");
                }
                if call.is_tested && member.sample.as_ref().is_some_and(|sample| !sample.is_literal) {
                    member.ty.collect_kinds(&mut self.sample_types);
                }
            }
            if call.responses.iter().any(|response| response.kind == "status") {
                self.uses.insert("statuses");
            }
            for ty in call.responses.iter().filter_map(|response| response.ty.as_ref()) {
                ty.collect_kinds(&mut self.types);
                self.uses.insert("answers");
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
            if call.accept.is_some() {
                self.uses.insert("accept");
            }
            if call.is_tested {
                self.uses.insert("tests");
                if !call.credentials.is_empty() {
                    self.uses.insert("credentials");
                }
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
fn undocumented(names: &mut Scope, type_name: Option<Escaped>) -> ResponseView {
    ResponseView {
        name: names.claim("default", IdentifierKind::Variant),
        type_name,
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
