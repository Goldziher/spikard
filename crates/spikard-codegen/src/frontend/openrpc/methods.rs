//! Methods, content descriptors, errors and examples.

use std::collections::HashSet;

use serde_json::Value;

use super::{Frontend, Resolved};
use crate::error::Result;
use crate::frontend::diagnostic::DiagnosticKind;
use crate::frontend::document::At;
use crate::frontend::naming::pascal;
use crate::ir::{
    Docs, MediaType, Operation, OperationBinding, Parameter, ParameterEncoding, ParameterLocation, ParamsStructure,
    Response, ResponseCondition, Schema, Tag, Type,
};

/// Method names that JSON-RPC 2.0 reserves for the server, such as `rpc.discover`.
const RESERVED_PREFIX: &str = "rpc.";

/// The media type of every JSON-RPC message.
const JSON: &str = "application/json";

/// The name of a result whose content descriptor was not read.
const UNNAMED_RESULT: &str = "result";

/// One example call.
struct Pairing<'a> {
    params: Vec<ExampleParam<'a>>,
    result: Option<Value>,
}

/// The value of one parameter in an example call.
struct ExampleParam<'a> {
    at: At<'a>,
    name: Option<String>,
    value: Option<Value>,
}

impl<'a> Frontend<'a> {
    pub(super) fn methods(&mut self) -> Result<Vec<Operation>> {
        let mut names = HashSet::new();
        let mut operations = Vec::new();
        for entry in self.root.required("methods")?.items()? {
            let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
                continue;
            };
            let name = at.required_string("name")?;
            if name.is_empty() {
                return Err(at.invalid("a method name must not be empty"));
            }
            if !names.insert(name.clone()) {
                return Err(entry.invalid(format!("the method name `{name}` is used more than once")));
            }
            if name.starts_with(RESERVED_PREFIX) {
                self.schemas.diagnostics.push(
                    DiagnosticKind::Unsupported,
                    at.pointer,
                    format!("the method `{name}` was left out: `{RESERVED_PREFIX}` names are reserved for the server"),
                );
                continue;
            }
            operations.extend(self.method(&at, name)?);
        }
        Ok(operations)
    }

    /// `None` when a parameter could not be read, which is reported.
    fn method(&mut self, at: &At<'a>, name: String) -> Result<Option<Operation>> {
        self.schemas.report_keys_except(
            at,
            &[&[
                "name",
                "tags",
                "summary",
                "description",
                "externalDocs",
                "params",
                "result",
                "deprecated",
                "servers",
                "errors",
                "paramStructure",
                "examples",
            ]],
            "method key",
        );
        let hint = pascal(&name);
        let structure = params_structure(at)?;
        let Some(mut parameters) = self.parameters(at, &hint)? else {
            self.schemas.diagnostics.push(
                DiagnosticKind::Unsupported,
                at.pointer.clone(),
                format!("the method `{name}` was left out, because one of its parameters was not read"),
            );
            return Ok(None);
        };
        self.check_order(at, structure, &parameters);
        let mut result = self.result(at, &hint)?;
        for pairing in self.pairings(at)? {
            self.add_examples(pairing, &mut parameters, result.as_mut());
        }
        let mut responses: Vec<_> = result.into_iter().collect();
        responses.extend(self.errors(at)?);
        Ok(Some(Operation {
            id: name.clone(),
            declared_id: true,
            binding: OperationBinding::JsonRpc {
                method: name,
                params: structure,
            },
            pointer: at.pointer.clone(),
            docs: Docs {
                summary: at.opt_string("summary")?,
                description: at.opt_string("description")?,
                deprecated: at.flag("deprecated")?,
                external_docs: self.schemas.external_docs(at)?,
                ..Docs::default()
            },
            tags: self.method_tags(at)?,
            parameters,
            request_body: None,
            responses,
            security: Vec::new(),
            servers: self.servers(at)?,
        }))
    }

    fn parameters(&mut self, method: &At<'a>, hint: &str) -> Result<Option<Vec<Parameter>>> {
        let mut parameters: Vec<Parameter> = Vec::new();
        for entry in method.items_of("params")? {
            let Some(descriptor) = self.resolve(&entry)? else {
                return Ok(None);
            };
            self.check_descriptor(&descriptor.at);
            let at = &descriptor.at;
            let name = at.required_string("name")?;
            if parameters.iter().any(|other| other.name == name) {
                return Err(entry.invalid(format!("the parameter `{name}` is declared twice")));
            }
            let hint = descriptor.type_hint(|| format!("{hint}{}", pascal(&name)));
            parameters.push(Parameter {
                name,
                location: ParameterLocation::RpcParams,
                required: at.flag("required")?,
                schema: self.schemas.lower(&at.required("schema")?, &hint)?,
                encoding: ParameterEncoding::Json,
                docs: Docs {
                    summary: at.opt_string("summary")?,
                    description: at.opt_string("description")?,
                    deprecated: at.flag("deprecated")?,
                    ..Docs::default()
                },
            });
        }
        Ok(Some(parameters))
    }

    /// Report a required parameter behind an optional one, unless the params have no order.
    fn check_order(&mut self, method: &At<'a>, structure: ParamsStructure, parameters: &[Parameter]) {
        if structure == ParamsStructure::ByName {
            return;
        }
        let misplaced = parameters
            .iter()
            .skip_while(|parameter| parameter.required)
            .find(|parameter| parameter.required);
        if let Some(parameter) = misplaced {
            self.schemas.diagnostics.push(
                DiagnosticKind::Conflict,
                method.pointer.clone(),
                format!(
                    "the required parameter `{}` follows an optional one; a call by position has to send both",
                    parameter.name
                ),
            );
        }
    }

    fn result(&mut self, method: &At<'a>, hint: &str) -> Result<Option<Response>> {
        let Some(entry) = method.get("result") else {
            return Ok(None);
        };
        // A method with an unknown result still answers.
        let Some(descriptor) = self.resolve(&entry)? else {
            return Ok(Some(Response {
                condition: ResponseCondition::RpcResult {
                    name: UNNAMED_RESULT.to_owned(),
                },
                description: None,
                headers: Vec::new(),
                content: vec![json(entry.pointer, Schema::new(Type::Any), Docs::default())],
            }));
        };
        self.check_descriptor(&descriptor.at);
        let at = &descriptor.at;
        let hint = descriptor.type_hint(|| format!("{hint}Result"));
        let schema = self.schemas.lower(&at.required("schema")?, &hint)?;
        let docs = Docs {
            summary: at.opt_string("summary")?,
            deprecated: at.flag("deprecated")?,
            ..Docs::default()
        };
        Ok(Some(Response {
            condition: ResponseCondition::RpcResult {
                name: at.required_string("name")?,
            },
            description: at.opt_string("description")?,
            headers: Vec::new(),
            content: vec![json(at.pointer.clone(), schema, docs)],
        }))
    }

    fn check_descriptor(&mut self, at: &At<'a>) {
        self.schemas.report_keys_except(
            at,
            &[&["name", "summary", "description", "required", "schema", "deprecated"]],
            "content descriptor key",
        );
    }

    fn errors(&mut self, method: &At<'a>) -> Result<Vec<Response>> {
        let mut responses = Vec::new();
        for entry in method.items_of("errors")? {
            let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
                continue;
            };
            self.schemas
                .report_keys_except(&at, &[&["code", "message", "data", "description"]], "error key");
            let code = at.required("code")?;
            let content = at.get("data").map(|data| {
                let docs = Docs {
                    examples: vec![data.node.to_value()],
                    ..Docs::default()
                };
                json(data.pointer, Schema::new(Type::Any), docs)
            });
            responses.push(Response {
                condition: ResponseCondition::RpcError {
                    code: at
                        .opt_number("code")?
                        .and_then(|number| number.as_i64())
                        .ok_or_else(|| code.invalid("an error code must be an integer"))?,
                    message: at.required_string("message")?,
                },
                description: at.opt_string("description")?,
                headers: Vec::new(),
                content: content.into_iter().collect(),
            });
        }
        Ok(responses)
    }

    /// The names of the method's tags. Adds the tags to those of the document.
    fn method_tags(&mut self, method: &At<'a>) -> Result<Vec<String>> {
        let mut names = Vec::new();
        for entry in method.items_of("tags")? {
            let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
                continue;
            };
            self.schemas
                .report_keys_except(&at, &[&["name", "summary", "description", "externalDocs"]], "tag key");
            let name = at.required_string("name")?;
            let docs = Docs {
                summary: at.opt_string("summary")?,
                description: at.opt_string("description")?,
                external_docs: self.schemas.external_docs(&at)?,
                ..Docs::default()
            };
            names.push(name.clone());
            match self.tags.iter_mut().find(|tag| tag.name == name) {
                None => self.tags.push(Tag { name, docs }),
                Some(known) if known.docs.is_empty() => known.docs = docs,
                Some(known) if docs.is_empty() || docs == known.docs => {}
                Some(_) => self.schemas.diagnostics.push(
                    DiagnosticKind::Conflict,
                    at.pointer,
                    format!("the tag `{name}` is documented differently elsewhere; the first text was used"),
                ),
            }
        }
        Ok(names)
    }

    fn pairings(&mut self, method: &At<'a>) -> Result<Vec<Pairing<'a>>> {
        let mut pairings = Vec::new();
        for entry in method.items_of("examples")? {
            let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
                continue;
            };
            self.schemas.report_keys_except(
                &at,
                &[&["name", "summary", "description", "params", "result"]],
                "example pairing key",
            );
            let mut params = Vec::new();
            for param in at.items_of("params")? {
                let (name, value) = self.example(&param)?;
                params.push(ExampleParam { at: param, name, value });
            }
            let result = match at.get("result") {
                Some(result) => self.example(&result)?.1,
                None => None,
            };
            pairings.push(Pairing { params, result });
        }
        Ok(pairings)
    }

    /// The name and the value of an example. An external one has neither.
    fn example(&mut self, entry: &At<'a>) -> Result<(Option<String>, Option<Value>)> {
        let Some(Resolved { at, .. }) = self.resolve(entry)? else {
            return Ok((None, None));
        };
        self.schemas
            .report_keys_except(&at, &[&["name", "summary", "description", "value"]], "example key");
        Ok((
            at.opt_string("name")?,
            at.get("value").map(|value| value.node.to_value()),
        ))
    }

    /// Give the values of an example call to the parameters and the result. The parameters are matched
    /// by name, or by position when none of the names is one of a parameter.
    fn add_examples(&mut self, pairing: Pairing<'a>, parameters: &mut [Parameter], result: Option<&mut Response>) {
        let named = pairing
            .params
            .iter()
            .any(|example| position(parameters, example.name.as_deref()).is_some());
        for (index, ExampleParam { at, name, value }) in pairing.params.into_iter().enumerate() {
            let Some(value) = value else {
                continue;
            };
            let target = if named {
                position(parameters, name.as_deref())
            } else {
                Some(index)
            };
            if let Some(parameter) = target.and_then(|index| parameters.get_mut(index)) {
                add_example(&mut parameter.docs, value);
            } else {
                self.schemas.diagnostics.push(
                    DiagnosticKind::Conflict,
                    at.pointer,
                    "an example of a parameter that the method does not have was left out",
                );
            }
        }
        if let (Some(value), Some(content)) = (pairing.result, result.and_then(|response| response.content.first_mut()))
        {
            add_example(&mut content.docs, value);
        }
    }
}

fn position(parameters: &[Parameter], name: Option<&str>) -> Option<usize> {
    parameters
        .iter()
        .position(|parameter| Some(parameter.name.as_str()) == name)
}

fn add_example(docs: &mut Docs, value: Value) {
    if !docs.examples.contains(&value) {
        docs.examples.push(value);
    }
}

fn json(pointer: String, schema: Schema, docs: Docs) -> MediaType {
    MediaType {
        content_type: JSON.to_owned(),
        pointer,
        schema: Some(schema),
        parts: Vec::new(),
        docs,
    }
}

fn params_structure(method: &At<'_>) -> Result<ParamsStructure> {
    let Some(at) = method.get("paramStructure") else {
        return Ok(ParamsStructure::default());
    };
    match at.string()? {
        "by-name" => Ok(ParamsStructure::ByName),
        "by-position" => Ok(ParamsStructure::ByPosition),
        "either" => Ok(ParamsStructure::Either),
        other => Err(at.invalid(format!("unknown parameter structure `{other}`"))),
    }
}
