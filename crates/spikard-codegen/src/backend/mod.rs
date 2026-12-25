//! Back ends: each renders the [`Api`](crate::ir::Api) representation as source code of one language.
//!
//! A back end is a [`Profile`], which says what the language can express, and a template in
//! `templates/`. The template holds all source text. [`view::View`] prepares what it reads: names from
//! a [`Scope`](crate::escape::Scope), types in declaration order and the inputs a handler can receive.
//! The client of an application and the tests that call it have a view of their own, [`client`].
//! What a language cannot express becomes a [`Diagnostic`], as in a front end.

mod addresses;
mod client;
mod credentials;
mod json_rpc;
mod order;
mod pattern;
mod python;
mod ruby;
mod rust;
mod sample;
mod sample_text;
mod schema;
mod security;
mod streams;
mod typescript;
mod union;
mod url;
mod view;

use minijinja::Value;
use minijinja::syntax::SyntaxConfig;
use serde::Serialize;

use self::json_rpc::Methods;
pub use self::json_rpc::Preview;
use self::streams::Streams;
use self::view::View;
use crate::error::{CodegenError, Result};
use crate::escape::{Escaped, Language, Scope};
use crate::frontend::{Diagnostic, DiagnosticKind, Diagnostics, Parsed, Support};
use crate::ir::{HttpMethod, Parameter, SpecFormat};
use crate::render;

/// A language that handlers are generated for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Backend {
    /// Serde types and handlers for the `spikard` crate.
    Rust,
    /// Handlers for the `spikard` package.
    Python(PythonModels),
    /// Zod schemas and handlers for `@spikard/node`.
    TypeScript,
    /// `Dry::Struct` classes and handlers for the `spikard` gem.
    Ruby,
}

/// How the Python back end declares object types.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum PythonModels {
    /// Standard library dataclasses. They keep the names on the wire and check no limits.
    #[default]
    Dataclass,
    /// `msgspec.Struct` classes, which rename fields and enforce limits.
    Msgspec,
}

/// Source code, and what the document contains that it does not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generated {
    pub code: String,
    /// The diagnostics of the front end, then those of the back end.
    pub diagnostics: Vec<Diagnostic>,
}

/// A tree of source files, and what the document contains that they do not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub files: Vec<ProjectFile>,
    /// The diagnostics of the front end, then those of the back end.
    pub diagnostics: Vec<Diagnostic>,
}

/// A file of a [`Project`]. Its name depends on the language only, never on the document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectFile {
    pub name: &'static str,
    pub extension: &'static str,
    pub owner: Owner,
    pub code: String,
}

/// Who changes a file after it was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// The generator, on every run.
    Generator,
    /// The user. A later run must not touch the file.
    User,
}

impl Generated {
    /// Treat every diagnostic as an error, as `--strict` asks for.
    ///
    /// # Errors
    ///
    /// [`CodegenError::UnsupportedConstructs`] with all of them when there is at least one.
    pub fn strict(self) -> Result<Self> {
        if self.diagnostics.is_empty() {
            Ok(self)
        } else {
            Err(CodegenError::UnsupportedConstructs(self.diagnostics))
        }
    }
}

impl Backend {
    pub const ALL: [Self; 5] = [
        Self::Rust,
        Self::Python(PythonModels::Dataclass),
        Self::Python(PythonModels::Msgspec),
        Self::TypeScript,
        Self::Ruby,
    ];

    /// The HTTP constructs this back end generates code for.
    #[must_use]
    pub const fn support(self) -> &'static Support {
        &self.profile().support
    }

    /// Generate one source file with the types, handler stubs and routes of `parsed`.
    ///
    /// Message channels have code only in a [`project`](Self::project). Here each of them is a diagnostic.
    ///
    /// # Errors
    ///
    /// [`CodegenError::Render`] when the template is wrong. What the language cannot express is a
    /// diagnostic, not an error.
    pub fn generate(self, parsed: Parsed) -> Result<Generated> {
        let profile = self.profile();
        let channels: Vec<Diagnostic> = parsed
            .api
            .streams
            .iter()
            .map(|stream| Diagnostic {
                kind: DiagnosticKind::Unsupported,
                pointer: stream.pointer.clone(),
                message: "a single file has no code for a channel".to_owned(),
            })
            .collect();
        let (view, mut diagnostics) = profile.view(parsed, &[]);
        diagnostics.extend(channels);
        let code = profile.render(&view, profile.template)?;
        Ok(Generated { code, diagnostics })
    }

    /// Generate the types, routes, client and tests of `parsed` apart from the handlers, which the
    /// user completes.
    ///
    /// The routes state an interface with one member for every operation. Handlers that lack a member
    /// fail the type check, or in Ruby the start of the application. The tests call the application
    /// through the client.
    ///
    /// For an `AsyncAPI` document the interface has one member for every channel, and there is a test that
    /// opens each channel and exchanges one message.
    ///
    /// For an `OpenRPC` document the interface has one member for every method, and the routes hold a
    /// dispatcher that answers the calls. There is no client and no test.
    ///
    /// # Errors
    ///
    /// The same as for [`generate`](Self::generate).
    pub fn project(self, parsed: Parsed) -> Result<Project> {
        let profile = self.profile();
        if parsed.api.source.format == SpecFormat::OpenRpc {
            return json_rpc::project(profile, parsed);
        }
        let has_channels = parsed.api.source.format == SpecFormat::AsyncApi;
        let files = if has_channels {
            profile.streams.files
        } else {
            profile.files
        };
        let (mut view, diagnostics) = profile.view(parsed, files);
        let files = files
            .iter()
            .map(|file| {
                view.show(file.part);
                let default = if has_channels && file.part != Part::Models {
                    profile.streams.template
                } else {
                    profile.template
                };
                let template = file.template.unwrap_or(default);
                Ok(ProjectFile {
                    name: file.name,
                    extension: file.extension.unwrap_or(profile.extension),
                    owner: file.part.owner(),
                    code: profile.render(&view, template)?,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Project { files, diagnostics })
    }

    const fn profile(self) -> &'static Profile {
        match self {
            Self::Rust => &rust::PROFILE,
            Self::Python(PythonModels::Dataclass) => &python::DATACLASS,
            Self::Python(PythonModels::Msgspec) => &python::MSGSPEC,
            Self::TypeScript => &typescript::PROFILE,
            Self::Ruby => &ruby::PROFILE,
        }
    }
}

/// The part of the output that a template writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
enum Part {
    /// Everything, in one file.
    Sketch,
    /// The file that makes the directory a module.
    Module,
    Models,
    /// The interface of the handlers, and the application that calls them.
    Routes,
    Handlers,
    /// A typed client with a method for every operation.
    Client,
    /// Tests of the application, one for every operation or message channel.
    Tests,
}

impl Part {
    const fn owner(self) -> Owner {
        match self {
            Self::Handlers => Owner::User,
            Self::Sketch | Self::Module | Self::Models | Self::Routes | Self::Client | Self::Tests => Owner::Generator,
        }
    }
}

/// A file of a project and the part it holds.
struct File {
    name: &'static str,
    part: Part,
    /// Instead of those of the profile.
    template: Option<&'static str>,
    /// Instead of that of the language.
    extension: Option<&'static str>,
}

impl File {
    const fn new(name: &'static str, part: Part) -> Self {
        Self {
            name,
            part,
            template: None,
            extension: None,
        }
    }

    const fn with_template(self, template: &'static str) -> Self {
        Self {
            template: Some(template),
            ..self
        }
    }

    const fn with_extension(self, extension: &'static str) -> Self {
        Self {
            extension: Some(extension),
            ..self
        }
    }
}

impl Profile {
    fn view(&self, parsed: Parsed, files: &[File]) -> (View, Vec<Diagnostic>) {
        let Parsed { api, diagnostics } = parsed.supported_by(&self.support);
        let mut diagnostics = Diagnostics::from(diagnostics);
        let view = View::new(&api, self, files, &mut diagnostics);
        (view, diagnostics.into_vec())
    }

    fn render(&self, view: &impl Serialize, template: &'static str) -> Result<String> {
        render_template(self.language, view, template)
    }
}

fn render_template(language: Language, view: &impl Serialize, template: &'static str) -> Result<String> {
    let write = || -> std::result::Result<String, minijinja::Error> {
        let mut environment = render::environment(language);
        environment.set_syntax(
            SyntaxConfig::builder()
                .trim_blocks(true)
                .lstrip_blocks(true)
                .keep_trailing_newline(true)
                .build()?,
        );
        environment
            .template_from_named_str(language.as_str(), template)?
            .render(Value::from(minijinja::value::Serde(view)))
    };
    write().map_err(|source| CodegenError::Render {
        language: language.as_str(),
        source,
    })
}

/// Names that a parameter cannot have: an argument of its own, names that the Python runtime gives a
/// meaning, and names in the code around the arguments.
const ARGUMENT_NAMES: [&str; 6] = ["body", "request", "req", "self", "api_handlers", "refusal"];

/// What a language can express, and the names its template uses.
struct Profile {
    language: Language,
    template: &'static str,
    extension: &'static str,
    /// The files of a project.
    files: &'static [File],
    /// A variant of the template, such as the kind of models.
    style: &'static str,
    support: Support,
    /// Methods whose request body the runtime does not hand to a handler.
    bodiless: &'static [HttpMethod],
    /// Types the template declares or imports.
    reserved_types: &'static [&'static str],
    /// Functions and variables the template declares or imports.
    reserved_functions: &'static [&'static str],
    /// Names a field cannot have because the types of other fields use them.
    reserved_fields: &'static [&'static str],
    fields: FieldNames,
    limits: Limits,
    /// JSON Schema keywords the language has no equivalent for.
    unknown_keywords: &'static [&'static str],
    /// Whether an object keeps the properties it does not declare.
    extra_properties: bool,
    /// Whether a type that is not a struct can refer to a type that is declared later.
    lazy_references: bool,
    /// Whether the validation library chooses between variants of the same JSON type, such as two
    /// objects. Otherwise the models do.
    any_union: bool,
    /// Whether the language can state that a value equals this one.
    literal: fn(&serde_json::Value) -> bool,
    /// The regular expression of the language that matches like the one of the document.
    pattern: fn(&str) -> Option<String>,
    inputs: Inputs,
    streams: Streams,
    json_rpc: Methods,
}

/// Where the name of a field comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldNames {
    /// The naming convention of the language. The template also writes the name on the wire.
    Convention,
    /// The name on the wire, which the models cannot override.
    Wire,
}

/// Where limits such as `minLength` are enforced.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Limits {
    /// Nowhere.
    None,
    /// On a field or a named type, whatever its type.
    Declaration,
    /// On a number, a string or an array in any position.
    Value,
}

/// How a handler receives its parameters.
#[derive(Clone, Copy)]
enum Inputs {
    /// It reads them from the request.
    Request {
        /// Whether the route gets a JSON Schema that the parameters are validated against.
        validated: bool,
    },
    /// By name, as arguments. The function names the argument or says why it cannot be passed.
    Arguments(fn(&Parameter, &mut Scope) -> std::result::Result<Escaped, String>),
}
