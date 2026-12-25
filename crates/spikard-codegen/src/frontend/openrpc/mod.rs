//! The `OpenRPC` 1.3 front end.
//!
//! [`parse`] reads a document into an [`Api`] whose operations are JSON-RPC methods. Schemas are JSON
//! Schema draft 7, as the specification says, and go through the same lowering as those of `OpenAPI`.
//!
//! | `OpenRPC` | Representation |
//! | --- | --- |
//! | Method name | [`Operation::id`](crate::ir::Operation::id) and the method of [`JsonRpc`](crate::ir::OperationBinding::JsonRpc) |
//! | `paramStructure` | [`ParamsStructure`](crate::ir::ParamsStructure) |
//! | `params` | [`Parameter`](crate::ir::Parameter)s in [`RpcParams`](crate::ir::ParameterLocation::RpcParams), in positional order |
//! | `result` | a response on [`RpcResult`](crate::ir::ResponseCondition::RpcResult); none when the method is only a notification |
//! | `errors` | responses on [`RpcError`](crate::ir::ResponseCondition::RpcError); the value of `data` is an example of the content |
//! | `examples` | the examples of each parameter and of the result |
//! | Tags of the methods | [`Api::tags`], once per name |
//!
//! A `description` of an error is read, although the specification does not define it.
//!
//! # What the representation does not carry
//!
//! Each of these produces a [`Diagnostic`](super::Diagnostic) at its JSON Pointer:
//!
//! - references to other documents. A method with such a parameter is left out, because the position of
//!   the others would be wrong;
//! - links and the external values of examples;
//! - methods whose name starts with `rpc.`, which JSON-RPC reserves for the server;
//! - keywords of draft 7 without a counterpart in [`ir`](crate::ir), such as `not`, `if` and
//!   `dependencies`, and the types of a tuple.
//!
//! Left out without a report, because no generated code depends on them: `x-` extensions, the names and
//! descriptions of examples, `required` of a result, the `summary` of a server that also has a
//! `description`, and reusable components other than schemas that nothing refers to.

mod methods;

use super::Parsed;
use super::diagnostic::DiagnosticKind;
use super::document::{At, Node};
use super::json_schema::{Dialect, SchemaLowering};
use super::naming::pascal;
use super::openapi::component_key;
use crate::error::{CodegenError, Result};
use crate::ir::{Api, ApiInfo, Contact, Docs, License, Server, ServerVariable, SpecFormat, SpecSource, Tag};

const SCHEMAS: &str = "/components/schemas/";

/// Parse an `OpenRPC` 1.3 document written in JSON or YAML.
///
/// # Errors
///
/// - [`CodegenError::SpecSyntax`] when the text is neither JSON nor YAML.
/// - [`CodegenError::UnsupportedSpecVersion`] when it is not an `OpenRPC` 1.3 document.
/// - [`CodegenError::InvalidSpec`] when it breaks a rule of the specification that the
///   representation depends on, such as an unresolved reference or a repeated method name.
pub fn parse(text: &str) -> Result<Parsed> {
    let document = Node::parse(text)?;
    let root = At::root(&document);
    let version = root.required_string("openrpc")?;
    if version != "1.3" && !version.starts_with("1.3.") {
        return Err(CodegenError::UnsupportedSpecVersion(format!("OpenRPC {version}")));
    }
    let mut frontend = Frontend {
        schemas: SchemaLowering::new(root.clone(), Dialect::Draft7, SCHEMAS),
        tags: Vec::new(),
        root,
    };
    frontend.check_document();

    let info = frontend.info()?;
    let root = frontend.root.clone();
    let servers = frontend.servers(&root)?;
    let components = match root.get("components") {
        Some(components) => components.entries_of("schemas")?,
        None => Vec::new(),
    };
    frontend.schemas.define_components(&components)?;
    let operations = frontend.methods()?;

    let Frontend { schemas, tags, .. } = frontend;
    let (types, diagnostics) = schemas.finish()?;
    Ok(Parsed {
        api: Api {
            source: SpecSource {
                format: SpecFormat::OpenRpc,
                version,
            },
            info,
            servers,
            tags,
            types,
            security_schemes: indexmap::IndexMap::new(),
            operations,
            streams: Vec::new(),
        },
        diagnostics: diagnostics.into_vec(),
    })
}

struct Frontend<'a> {
    root: At<'a>,
    schemas: SchemaLowering<'a>,
    /// The tags of the methods read so far. A document has no list of its own.
    tags: Vec<Tag>,
}

/// A reusable object after following its `$ref`s.
struct Resolved<'a> {
    at: At<'a>,
    /// The key of the component it came from, if it was referenced.
    component: Option<String>,
}

impl Resolved<'_> {
    /// The name of types defined inside the object: its component, or `inline` when it is written in
    /// place.
    fn type_hint(&self, inline: impl FnOnce() -> String) -> String {
        self.component.as_deref().map_or_else(inline, pascal)
    }
}

impl<'a> Frontend<'a> {
    fn check_document(&mut self) {
        let root = self.root.clone();
        self.schemas.report_keys_except(
            &root,
            &[&["openrpc", "info", "servers", "methods", "components", "externalDocs"]],
            "document key",
        );
        if let Some(components) = root.get("components") {
            self.schemas.report_keys_except(
                &components,
                &[&[
                    "contentDescriptors",
                    "schemas",
                    "examples",
                    "errors",
                    "examplePairings",
                    "tags",
                ]],
                "component section",
            );
        }
    }

    fn info(&mut self) -> Result<ApiInfo> {
        let root = self.root.clone();
        let info = root.required("info")?;
        self.schemas.report_keys_except(
            &info,
            &[&[
                "title",
                "description",
                "termsOfService",
                "contact",
                "license",
                "version",
            ]],
            "info key",
        );
        Ok(ApiInfo {
            title: info.required_string("title")?,
            version: info.required_string("version")?,
            docs: Docs {
                description: info.opt_string("description")?,
                external_docs: self.schemas.external_docs(&root)?,
                ..Docs::default()
            },
            terms_of_service: info.opt_string("termsOfService")?,
            contact: info.get("contact").map(|at| self.contact(&at)).transpose()?,
            license: info.get("license").map(|at| self.license(&at)).transpose()?,
        })
    }

    fn contact(&mut self, at: &At<'a>) -> Result<Contact> {
        self.schemas
            .report_keys_except(at, &[&["name", "url", "email"]], "contact key");
        Ok(Contact {
            name: at.opt_string("name")?,
            url: at.opt_string("url")?,
            email: at.opt_string("email")?,
        })
    }

    fn license(&mut self, at: &At<'a>) -> Result<License> {
        self.schemas.report_keys_except(at, &[&["name", "url"]], "license key");
        Ok(License {
            name: at.required_string("name")?,
            identifier: None,
            url: at.opt_string("url")?,
        })
    }

    /// The servers of the document or of a method.
    fn servers(&mut self, owner: &At<'a>) -> Result<Vec<Server>> {
        owner
            .items_of("servers")?
            .iter()
            .map(|server| {
                self.schemas.report_keys_except(
                    server,
                    &[&["name", "url", "summary", "description", "variables"]],
                    "server key",
                );
                let summary = server.opt_string("summary")?;
                Ok(Server {
                    name: server.opt_string("name")?,
                    url: server.required_string("url")?,
                    protocol: None,
                    description: server.opt_string("description")?.or(summary),
                    variables: self.server_variables(server)?,
                })
            })
            .collect()
    }

    fn server_variables(&mut self, server: &At<'a>) -> Result<Vec<ServerVariable>> {
        server
            .entries_of("variables")?
            .into_iter()
            .map(|(name, variable)| {
                self.schemas.report_keys_except(
                    &variable,
                    &[&["default", "enum", "description"]],
                    "server variable key",
                );
                Ok(ServerVariable {
                    name: name.to_owned(),
                    default: variable.required_string("default")?,
                    allowed: variable.strings_of("enum")?,
                    description: variable.opt_string("description")?,
                })
            })
            .collect()
    }

    /// Follow the `$ref`s of a reusable object. `None` means the chain leaves the document, which is
    /// reported.
    fn resolve(&mut self, at: &At<'a>) -> Result<Option<Resolved<'a>>> {
        let mut current = at.clone();
        let mut component = None;
        let mut seen = vec![current.pointer.clone()];
        while let Some(reference) = current.opt_string("$ref")? {
            self.schemas
                .report_keys_except(&current, &[&["$ref"]], "key next to `$ref`");
            let Some(fragment) = reference.strip_prefix('#') else {
                self.schemas.diagnostics.push(
                    DiagnosticKind::ExternalReference,
                    current.pointer.clone(),
                    format!("external reference `{reference}` was not read; the object was left out"),
                );
                return Ok(None);
            };
            let target = self
                .root
                .follow(fragment)
                .ok_or_else(|| current.invalid(format!("unresolved reference `{reference}`")))?;
            if seen.contains(&target.pointer) {
                return Err(current.invalid(format!("reference `{reference}` leads back to itself")));
            }
            seen.push(target.pointer.clone());
            component = component_key(&target.pointer);
            current = target;
        }
        current.expect_object()?;
        Ok(Some(Resolved { at: current, component }))
    }
}
