//! The `OpenAPI` 3.0 and 3.1 front end.
//!
//! [`parse`] reads a document into an [`Api`]. The document is walked directly, not through a typed
//! model: one walk covers both versions, and every diagnostic and error has the JSON Pointer of the
//! construct it is about.
//!
//! # Supported versions
//!
//! Every `3.0.x` and `3.1.x` document is read. Swagger 2.0 and other versions fail with
//! [`CodegenError::UnsupportedSpecVersion`].
//!
//! | Construct | 3.0 | 3.1 |
//! | --- | --- | --- |
//! | Null | `nullable: true` | `type: "null"`, `type: [T, "null"]`, and a null variant in `oneOf` or `anyOf` |
//! | Several types | `oneOf`, `anyOf` | also a `type` array |
//! | Constants | `enum` with one value | also `const` |
//! | Schema examples | `example` | `example` and `examples` |
//! | Exclusive bounds | boolean `exclusiveMinimum` and `exclusiveMaximum` | the numeric form |
//! | Binary strings | `format: binary`, `format: byte` | also `contentEncoding` and `contentMediaType` for base64 and octet-stream |
//! | Schema keywords beside `$ref` | ignored by the specification | annotations, bounds and `default` are applied |
//! | `description` beside another `$ref` | ignored by the specification | replaces the description of the target |
//! | Boolean schemas | only `additionalProperties` | everywhere; `false` is widened with a diagnostic |
//!
//! A schema keyword from the other column is applied, with a
//! [`VersionMismatch`](super::DiagnosticKind::VersionMismatch) diagnostic. So is a description or an
//! annotation beside a `$ref` in 3.0.
//!
//! Both versions share all HTTP methods, path items behind a local `$ref`, all media types, parameter
//! styles, multipart encoding, response headers, every security scheme type and servers with
//! variables. A back end may support less; it reports the difference through
//! [`Support`](super::Support).
//!
//! # What the representation does not carry
//!
//! Each of these produces a [`Diagnostic`](super::Diagnostic) at its JSON Pointer:
//!
//! - references to other documents, for schemas, path items and every reusable object;
//! - callbacks, links, webhooks and XML mappings;
//! - JSON Schema keywords without a counterpart in [`ir`](crate::ir), such as `not`, `prefixItems`,
//!   `patternProperties`, `if` and `$dynamicRef`;
//! - keys beside the `$ref` of a path item;
//! - `oneOf`, `anyOf` or `allOf` beside each other or beside `enum` or `const`, and `oneOf` or `anyOf`
//!   beside `properties` or `items`: only one of them determines the type;
//! - `format`, `contentEncoding` or `contentMediaType` in a schema without a `type`.
//!
//! Three things are left out without a report, because no generated code depends on them: `x-`
//! extensions, the names and summaries of examples and the descriptions of `OAuth2` scopes, and
//! reusable components other than schemas that nothing refers to.

mod operations;
pub(super) mod security;

use indexmap::IndexMap;

use self::security::Security;
use super::Parsed;
use super::document::{At, Node, unescape_token};
use super::json_schema::{Dialect, SchemaLowering};
use crate::error::{CodegenError, Result};
use crate::ir::{Api, ApiInfo, Contact, Docs, License, Server, ServerVariable, SpecFormat, SpecSource, Tag};

const SCHEMAS: &str = "/components/schemas/";

/// Parse an `OpenAPI` 3.0 or 3.1 document written in JSON or YAML.
///
/// # Errors
///
/// - [`CodegenError::SpecSyntax`] when the text is neither JSON nor YAML.
/// - [`CodegenError::UnsupportedSpecVersion`] when it is not an `OpenAPI` 3.0 or 3.1 document.
/// - [`CodegenError::InvalidSpec`] when it breaks a rule of the specification that the
///   representation depends on, such as an unresolved reference or a repeated `operationId`.
pub fn parse(text: &str) -> Result<Parsed> {
    let document = Node::parse(text)?;
    let root = At::root(&document);
    let (version, dialect) = version(&root)?;
    let mut frontend = Frontend {
        schemas: SchemaLowering::new(root.clone(), dialect, SCHEMAS),
        root,
    };
    frontend.check_document();

    let info = frontend.info()?;
    let servers = frontend.servers()?;
    let tags = frontend.tags()?;
    let security = frontend.security()?;
    let components = frontend.components()?;
    frontend.schemas.define_components(&components)?;
    let operations = frontend.operations(&security)?;

    let (types, diagnostics) = frontend.schemas.finish()?;
    Ok(Parsed {
        api: Api {
            source: SpecSource {
                format: SpecFormat::OpenApi,
                version,
            },
            info,
            servers,
            tags,
            types,
            security_schemes: security.schemes,
            operations,
            streams: Vec::new(),
        },
        diagnostics: diagnostics.into_vec(),
    })
}

fn version(root: &At<'_>) -> Result<(String, Dialect)> {
    if let Some(swagger) = root.get("swagger") {
        return Err(CodegenError::UnsupportedSpecVersion(format!(
            "Swagger {}",
            swagger.string().unwrap_or("2.0")
        )));
    }
    let version = root.required_string("openapi")?;
    let is = |minor: &str| version == minor || version.starts_with(&format!("{minor}."));
    let dialect = if is("3.0") {
        Dialect::OpenApi30
    } else if is("3.1") {
        Dialect::OpenApi31
    } else {
        return Err(CodegenError::UnsupportedSpecVersion(format!("OpenAPI {version}")));
    };
    Ok((version, dialect))
}

struct Frontend<'a> {
    root: At<'a>,
    schemas: SchemaLowering<'a>,
}

/// A reusable object after following its `$ref`s.
struct Resolved<'a> {
    at: At<'a>,
    /// The key of the component it came from, if it was referenced.
    component: Option<String>,
    /// The `description` beside the outermost `$ref` that has one.
    description: Option<String>,
}

impl Resolved<'_> {
    /// The description at the reference, or else the object's own.
    fn description(&self) -> Result<Option<String>> {
        self.description
            .clone()
            .map_or_else(|| self.at.opt_string("description"), |text| Ok(Some(text)))
    }
}

/// Keys that may stand beside the `$ref` of a reusable object. A `summary` has no effect: the
/// representation has none for any object that can be referenced this way.
const REFERENCE_KEYS: &[&str] = &["$ref", "summary", "description"];

impl<'a> Frontend<'a> {
    fn check_document(&mut self) {
        let root = self.root.clone();
        self.schemas.report_keys_except(
            &root,
            &[&[
                "openapi",
                "info",
                "servers",
                "paths",
                "components",
                "security",
                "tags",
                "externalDocs",
            ]],
            "document key",
        );
        if let Some(components) = root.get("components") {
            self.schemas.report_keys_except(
                &components,
                &[&[
                    "schemas",
                    "responses",
                    "parameters",
                    "examples",
                    "requestBodies",
                    "headers",
                    "securitySchemes",
                    "pathItems",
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
                "summary",
                "description",
                "termsOfService",
                "contact",
                "license",
                "version",
            ]],
            "info key",
        );
        let root = self.root.clone();
        Ok(ApiInfo {
            title: info.required_string("title")?,
            version: info.required_string("version")?,
            docs: Docs {
                summary: info.opt_string("summary")?,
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
        self.schemas
            .report_keys_except(at, &[&["name", "identifier", "url"]], "license key");
        Ok(License {
            name: at.required_string("name")?,
            identifier: at.opt_string("identifier")?,
            url: at.opt_string("url")?,
        })
    }

    fn servers(&mut self) -> Result<Vec<Server>> {
        let root = self.root.clone();
        self.servers_of(&root)
    }

    fn servers_of(&mut self, owner: &At<'a>) -> Result<Vec<Server>> {
        owner
            .items_of("servers")?
            .iter()
            .map(|server| {
                self.schemas
                    .report_keys_except(server, &[&["url", "description", "variables"]], "server key");
                Ok(Server {
                    name: None,
                    url: server.required_string("url")?,
                    protocol: None,
                    description: server.opt_string("description")?,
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

    fn tags(&mut self) -> Result<Vec<Tag>> {
        self.root
            .items_of("tags")?
            .iter()
            .map(|tag| {
                self.schemas
                    .report_keys_except(tag, &[&["name", "description", "externalDocs"]], "tag key");
                Ok(Tag {
                    name: tag.required_string("name")?,
                    docs: Docs {
                        description: tag.opt_string("description")?,
                        external_docs: self.schemas.external_docs(tag)?,
                        ..Docs::default()
                    },
                })
            })
            .collect()
    }

    fn components(&self) -> Result<Vec<(&'a str, At<'a>)>> {
        self.root
            .get("components")
            .map_or_else(|| Ok(Vec::new()), |components| components.entries_of("schemas"))
    }

    fn security(&mut self) -> Result<Security> {
        let root = self.root.clone();
        let schemes = root
            .get("components")
            .map_or_else(|| Ok(Vec::new()), |components| components.entries_of("securitySchemes"))?;
        let mut declared = IndexMap::with_capacity(schemes.len());
        for (name, at) in schemes {
            // An external scheme stays undeclared, which `requirements` reports as an error if used.
            if let Some(resolved) = self.resolve(&at)? {
                declared.insert(name.to_owned(), self.security_scheme(&resolved)?);
            }
        }
        Security::new(&root, declared)
    }

    /// Follow the `$ref`s of a reusable object. `None` means the chain leaves the document, which is
    /// reported.
    fn resolve(&mut self, at: &At<'a>) -> Result<Option<Resolved<'a>>> {
        self.follow(at, REFERENCE_KEYS)
    }

    /// Follow the `$ref`s from `at`, reporting every key beside one that is not in `siblings`.
    fn follow(&mut self, at: &At<'a>, siblings: &[&str]) -> Result<Option<Resolved<'a>>> {
        let mut current = at.clone();
        let mut component = None;
        let mut description = None;
        let mut seen = vec![current.pointer.clone()];
        while let Some(reference) = current.opt_string("$ref")? {
            self.schemas
                .report_keys_except(&current, &[siblings], "key next to `$ref`");
            if let Some(own) = current.get("description").filter(|_| siblings.contains(&"description")) {
                self.schemas
                    .expect_dialect(&own, Dialect::OpenApi31, "a `description` next to `$ref`");
                let text = own.string()?;
                if description.is_none() {
                    description = Some(text.to_owned());
                }
            }
            let Some(fragment) = reference.strip_prefix('#') else {
                self.schemas.diagnostics.push(
                    super::DiagnosticKind::ExternalReference,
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
        Ok(Some(Resolved {
            at: current,
            component,
            description,
        }))
    }
}

/// The key of the reusable component a pointer names, if it names a whole one.
pub(super) fn component_key(pointer: &str) -> Option<String> {
    let (_section, key) = pointer.strip_prefix("/components/")?.split_once('/')?;
    (!key.contains('/')).then(|| unescape_token(key))
}
