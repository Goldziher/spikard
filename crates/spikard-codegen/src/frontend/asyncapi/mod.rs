//! The `AsyncAPI` 3.0 front end.
//!
//! [`parse`] reads a document into an [`Api`] whose [`streams`](Api::streams) are its channels. Every
//! `3.0.x` document is read. Other versions fail with [`CodegenError::UnsupportedSpecVersion`].
//!
//! # Protocols
//!
//! The servers of a channel decide its transport:
//!
//! | Protocol | Transport |
//! | --- | --- |
//! | `ws`, `wss`, `websocket`, `websockets` | [`WebSocket`](crate::ir::StreamTransport::WebSocket) |
//! | `http`, `https` | [`ServerSentEvents`](crate::ir::StreamTransport::ServerSentEvents), or `WebSocket` if the channel has a `ws` binding |
//! | `sse`, `server-sent-events` | [`ServerSentEvents`](crate::ir::StreamTransport::ServerSentEvents) |
//!
//! Any other protocol is a [`CodegenError::UnsupportedProtocol`], and so is a channel on which the
//! application only receives over HTTP. Nothing is assumed: a channel without a server is an error
//! unless it has a `ws` binding, and so is a channel offered over both transports.
//!
//! # What is applied although the specification does not allow it
//!
//! Each of these produces a [`Diagnostic`](super::Diagnostic):
//!
//! - the `schema` of a parameter, which is `AsyncAPI` 2 syntax;
//! - `nullable` and the other `OpenAPI` 3.0 schema keywords, and schema keywords beside a `$ref`;
//! - an address placeholder without a parameter, which becomes a string;
//! - a channel without an address, which gets its key as the address.
//!
//! An operation may refer to a message through its component instead of its channel.
//!
//! # What the representation does not carry
//!
//! Each of these produces a [`Diagnostic`](super::Diagnostic) at its JSON Pointer:
//!
//! - references to other documents. A server, operation, security scheme or trait in another document
//!   is an error, because its protocol or its security would be lost;
//! - payloads in a schema language other than JSON Schema;
//! - bindings, except the `ws` binding of a channel and the `http` binding of an operation over
//!   server-sent events, whose `query` and `headers` become parameters;
//! - operations that receive over server-sent events, whose `security` is applied to the channel, and
//!   replies to an event;
//! - the address of a reply and the `location` of a parameter, which are found at run time.
//!
//! These are left out without a report, because no generated code depends on them: `x-` extensions, the
//! `id` of the document, tags other than those of `info`, titles and summaries of servers, the names,
//! summaries and headers of message examples, descriptions of `OAuth2` scopes and correlation ids, and
//! reusable components other than schemas and security schemes that nothing refers to.

mod channels;
mod operations;
mod security;
mod servers;

use indexmap::IndexMap;

use super::document::{At, Node};
use super::json_schema::{Dialect, SchemaLowering};
use super::naming::NamePool;
use super::openapi::component_key;
use super::{DiagnosticKind, Parsed};
use crate::error::{CodegenError, Result};
use crate::ir::{Api, ApiInfo, Contact, Docs, ExternalDocs, License, SecurityScheme, SpecFormat, SpecSource, Tag};

const SCHEMAS: &str = "/components/schemas/";

/// The schema of a component whose own format cannot be read.
static ANY_VALUE: Node = Node::Bool(true);

/// Parse an `AsyncAPI` 3.0 document written in JSON or YAML.
///
/// # Errors
///
/// - [`CodegenError::SpecSyntax`] when the text is neither JSON nor YAML.
/// - [`CodegenError::UnsupportedSpecVersion`] when it is not an `AsyncAPI` 3.0 document.
/// - [`CodegenError::UnsupportedProtocol`] when a channel needs a transport Spikard does not have.
/// - [`CodegenError::InvalidSpec`] when it breaks a rule of the specification that the
///   representation depends on, such as an unresolved reference or a missing protocol.
pub fn parse(text: &str) -> Result<Parsed> {
    let document = Node::parse(text)?;
    let root = At::root(&document);
    let version = version(&root)?;
    let mut frontend = Frontend {
        schemas: SchemaLowering::new(root.clone(), Dialect::AsyncApi30, SCHEMAS),
        root,
        security_schemes: IndexMap::new(),
        scheme_names: NamePool::default(),
    };
    frontend.check_document();

    let info = frontend.info()?;
    let tags = frontend.tags()?;
    frontend.declare_security_schemes()?;
    let components = frontend.components()?;
    frontend.schemas.define_components(&components)?;
    let entries = frontend.servers()?;
    let channels = frontend.channels(&entries)?;
    let streams = frontend.operations(channels)?;

    let (types, diagnostics) = frontend.schemas.finish()?;
    Ok(Parsed {
        api: Api {
            source: SpecSource {
                format: SpecFormat::AsyncApi,
                version,
            },
            info,
            servers: entries.into_iter().map(|entry| entry.server).collect(),
            tags,
            types,
            security_schemes: frontend.security_schemes,
            operations: Vec::new(),
            streams,
        },
        diagnostics: diagnostics.into_vec(),
    })
}

fn version(root: &At<'_>) -> Result<String> {
    let version = root.required_string("asyncapi")?;
    if version == "3.0" || version.starts_with("3.0.") {
        Ok(version)
    } else {
        Err(CodegenError::UnsupportedSpecVersion(format!("AsyncAPI {version}")))
    }
}

struct Frontend<'a> {
    root: At<'a>,
    schemas: SchemaLowering<'a>,
    security_schemes: IndexMap<String, SecurityScheme>,
    /// Names for the security schemes that are written where they are used.
    scheme_names: NamePool,
}

/// An object after following its `$ref`s.
struct Resolved<'a> {
    at: At<'a>,
    /// The pointers on the way: where the reference is written, and every target.
    trail: Trail,
    /// The key of the component it came from, if it was referenced.
    component: Option<String>,
}

/// The JSON Pointers from a reference to the object it leads to.
#[derive(Debug, Clone)]
struct Trail(Vec<String>);

impl Trail {
    /// The indices of the `declared` objects this leads to.
    ///
    /// One is on the way when the reference names it. Otherwise the reference may name the component
    /// that a declaration refers to as well, which is then every declaration of that component.
    fn find<'t>(&self, declared: &(impl Iterator<Item = &'t Self> + Clone)) -> Vec<usize> {
        let indices = |matches: &dyn Fn(&Self) -> bool| -> Vec<usize> {
            declared
                .clone()
                .enumerate()
                .filter(|(_, other)| matches(other))
                .map(|(index, _)| index)
                .collect()
        };
        let named = indices(&|other: &Self| other.0.first().is_some_and(|start| self.0.contains(start)));
        if named.is_empty() {
            indices(&|other: &Self| other.0.last() == self.0.last())
        } else {
            named
        }
    }
}

impl<'a> Frontend<'a> {
    fn check_document(&mut self) {
        let root = self.root.clone();
        self.schemas.report_keys_except(
            &root,
            &[&[
                "asyncapi",
                "id",
                "info",
                "servers",
                "defaultContentType",
                "channels",
                "operations",
                "components",
            ]],
            "document key",
        );
        if let Some(components) = root.get("components") {
            self.schemas.report_keys_except(
                &components,
                &[&[
                    "schemas",
                    "servers",
                    "channels",
                    "operations",
                    "messages",
                    "securitySchemes",
                    "serverVariables",
                    "parameters",
                    "correlationIds",
                    "replies",
                    "replyAddresses",
                    "externalDocs",
                    "tags",
                    "operationTraits",
                    "messageTraits",
                    "serverBindings",
                    "channelBindings",
                    "operationBindings",
                    "messageBindings",
                ]],
                "component section",
            );
        }
    }

    fn info(&mut self) -> Result<ApiInfo> {
        let info = self.root.required("info")?;
        self.schemas.report_keys_except(
            &info,
            &[&[
                "title",
                "version",
                "description",
                "termsOfService",
                "contact",
                "license",
                "tags",
                "externalDocs",
            ]],
            "info key",
        );
        Ok(ApiInfo {
            title: info.required_string("title")?,
            version: info.required_string("version")?,
            docs: Docs {
                description: info.opt_string("description")?,
                external_docs: self.external_docs(std::slice::from_ref(&info))?,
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

    fn tags(&mut self) -> Result<Vec<Tag>> {
        let mut tags = Vec::new();
        for entry in self.root.required("info")?.items_of("tags")? {
            let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
                continue;
            };
            self.schemas
                .report_keys_except(&at, &[&["name", "description", "externalDocs"]], "tag key");
            tags.push(Tag {
                name: at.required_string("name")?,
                docs: Docs {
                    description: at.opt_string("description")?,
                    external_docs: self.external_docs(std::slice::from_ref(&at))?,
                    ..Docs::default()
                },
            });
        }
        Ok(tags)
    }

    /// The named schemas. One in a format that cannot be read accepts any value.
    fn components(&mut self) -> Result<Vec<(&'a str, At<'a>)>> {
        let Some(components) = self.root.get("components") else {
            return Ok(Vec::new());
        };
        components
            .entries_of("schemas")?
            .into_iter()
            .map(|(name, at)| {
                let schema = self.schema_of(&at)?.unwrap_or(At {
                    node: &ANY_VALUE,
                    pointer: at.pointer,
                });
                Ok((name, schema))
            })
            .collect()
    }

    /// The schema inside a multi-format schema object, or `at` itself when it is a plain schema.
    /// `None` means the format cannot be read, which is reported.
    fn schema_of(&mut self, at: &At<'a>) -> Result<Option<At<'a>>> {
        let Some(format) = at.get("schemaFormat") else {
            return Ok(Some(at.clone()));
        };
        let schema = at.required("schema")?;
        let name = format.string()?;
        if is_json_schema(name) {
            return Ok(Some(schema));
        }
        self.unsupported(
            &format,
            format!("schemas in the format `{name}` are not read; the type is any value"),
        );
        Ok(None)
    }

    /// Follow the `$ref`s from `at`. `None` means the chain leaves the document, which is reported.
    fn resolve(&mut self, at: &At<'a>) -> Result<Option<Resolved<'a>>> {
        let mut current = at.clone();
        let mut trail = vec![current.pointer.clone()];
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
            if trail.contains(&target.pointer) {
                return Err(current.invalid(format!("reference `{reference}` leads back to itself")));
            }
            trail.push(target.pointer.clone());
            current = target;
        }
        current.expect_object()?;
        Ok(Some(Resolved {
            component: (trail.len() > 1).then(|| component_key(&current.pointer)).flatten(),
            trail: Trail(trail),
            at: current,
        }))
    }

    /// Like [`Frontend::resolve`], for an object that cannot be left out.
    fn resolve_required(&mut self, at: &At<'a>, what: &str) -> Result<Resolved<'a>> {
        self.resolve(at)?
            .ok_or_else(|| at.invalid(format!("{what} in another document cannot be read")))
    }

    /// `at` and then its traits, in the order of precedence: a value of the object itself wins over
    /// its traits, and a later trait over an earlier one.
    fn layers(&mut self, at: &At<'a>) -> Result<Vec<At<'a>>> {
        let mut layers = vec![at.clone()];
        for entry in at.items_of("traits")?.iter().rev() {
            // A trait can hold the security of an operation, so it is never left out.
            layers.push(self.resolve_required(entry, "a trait")?.at);
        }
        Ok(layers)
    }

    /// The documentation in `layers`.
    fn docs(&mut self, layers: &[At<'a>]) -> Result<Docs> {
        Ok(Docs {
            title: text(layers, "title")?,
            summary: text(layers, "summary")?,
            description: text(layers, "description")?,
            external_docs: self.external_docs(layers)?,
            ..Docs::default()
        })
    }

    fn external_docs(&mut self, layers: &[At<'a>]) -> Result<Option<ExternalDocs>> {
        let Some(entry) = first(layers, "externalDocs") else {
            return Ok(None);
        };
        let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
            return Ok(None);
        };
        self.schemas
            .report_keys_except(&at, &[&["url", "description"]], "external documentation key");
        Ok(Some(ExternalDocs {
            url: at.required_string("url")?,
            description: at.opt_string("description")?,
        }))
    }

    /// The bindings of `owner` by protocol.
    fn bindings(&mut self, owner: &At<'a>) -> Result<Vec<(&'a str, At<'a>)>> {
        let Some(entry) = owner.get("bindings") else {
            return Ok(Vec::new());
        };
        let Some(Resolved { at, .. }) = self.resolve(&entry)? else {
            return Ok(Vec::new());
        };
        Ok(at
            .entries()?
            .into_iter()
            .filter(|(protocol, _)| !protocol.starts_with("x-"))
            .collect())
    }

    /// Report every binding of `owner`, for an object whose bindings are not used.
    fn report_bindings(&mut self, owner: &At<'a>) -> Result<()> {
        for (protocol, binding) in self.bindings(owner)? {
            self.report_binding(protocol, &binding);
        }
        Ok(())
    }

    fn report_binding(&mut self, protocol: &str, binding: &At<'a>) {
        self.unsupported(binding, format!("the `{protocol}` binding was left out"));
    }

    fn unsupported(&mut self, at: &At<'a>, message: impl Into<String>) {
        self.schemas
            .diagnostics
            .push(DiagnosticKind::Unsupported, at.pointer.clone(), message);
    }

    fn conflict(&mut self, at: &At<'a>, message: impl Into<String>) {
        self.schemas
            .diagnostics
            .push(DiagnosticKind::Conflict, at.pointer.clone(), message);
    }
}

/// The member `key` of the first of `layers` that has it.
fn first<'a>(layers: &[At<'a>], key: &str) -> Option<At<'a>> {
    layers.iter().find_map(|layer| layer.get(key))
}

/// The string at `key` in the first of `layers` that has it.
fn text(layers: &[At<'_>], key: &str) -> Result<Option<String>> {
    first(layers, key).map(|at| at.string().map(str::to_owned)).transpose()
}

/// Whether a `schemaFormat` names a dialect of JSON Schema, whatever its version and syntax.
fn is_json_schema(format: &str) -> bool {
    let essence = format.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let name = essence
        .strip_suffix("+json")
        .or_else(|| essence.strip_suffix("+yaml"))
        .unwrap_or(&essence);
    matches!(
        name,
        "application/vnd.aai.asyncapi" | "application/schema" | "application/vnd.oai.openapi"
    )
}

#[cfg(test)]
mod tests {
    use super::{Trail, is_json_schema};

    fn trail(pointers: &[&str]) -> Trail {
        Trail(pointers.iter().map(|pointer| (*pointer).to_owned()).collect())
    }

    #[test]
    fn schema_formats_are_compared_without_version_and_syntax() {
        for format in [
            "application/vnd.aai.asyncapi;version=3.0.0",
            "application/vnd.aai.asyncapi+json;version=3.0.0",
            "application/schema+yaml;version=draft-07",
            "application/vnd.oai.openapi;version=3.0.0",
        ] {
            assert!(is_json_schema(format), "{format}");
        }
        for format in ["application/vnd.apache.avro;version=1.9.0", "application/json", ""] {
            assert!(!is_json_schema(format), "{format}");
        }
    }

    #[test]
    fn a_reference_finds_the_declaration_it_names_before_others_of_the_same_component() {
        let declared = [
            trail(&["/channels/chat/messages/a", "/components/messages/M"]),
            trail(&["/channels/chat/messages/b", "/components/messages/M"]),
            trail(&["/channels/chat/messages/c"]),
        ];
        let find = |pointers: &[&str]| trail(pointers).find(&declared.iter());
        assert_eq!(
            find(&["/at", "/channels/chat/messages/b", "/components/messages/M"]),
            [1]
        );
        assert_eq!(find(&["/at", "/components/messages/M"]), [0, 1]);
        assert_eq!(find(&["/at", "/channels/chat/messages/c"]), [2]);
        assert!(find(&["/at", "/components/messages/N"]).is_empty());
    }
}
