//! JSON-RPC methods as source code.
//!
//! The generated routes hold a dispatcher that owns the JSON-RPC envelope: it answers batches and
//! notifications, checks the params and turns the typed error of a handler into the error of the
//! answer. It does not register the methods with the JSON-RPC router of the runtime, because that one
//! gives a handler no way to answer with an error code of its own.

use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, Value};

use super::view::View;
use super::view::json_rpc::{RpcView, report_others, with_params};
use super::{Backend, File, Part, Profile, Project, ProjectFile};
use crate::error::{CodegenError, Result};
use crate::escape::{Language, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics, Parsed};
use crate::render;

/// The name that the template of the models has for the templates that import it.
const MODELS: &str = "models";

/// A language whose JSON-RPC code is a preview. Its handlers receive decoded JSON, without models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preview {
    /// A dispatcher class. The code that serves it over HTTP is up to the user.
    Php,
    /// A dispatcher module. The code that serves it over HTTP is up to the user.
    Elixir,
}

impl Backend {
    /// Generate the models, a dispatcher and the handlers of the JSON-RPC methods of `parsed`.
    ///
    /// The dispatcher states an interface with one member for every method. The handlers belong to the
    /// user. Until a method is implemented, it answers with a JSON-RPC error.
    ///
    /// # Errors
    ///
    /// The same as for [`generate`](Self::generate).
    pub fn json_rpc(self, parsed: Parsed) -> Result<Project> {
        let profile = self.profile();
        let mut diagnostics = Diagnostics::from(parsed.diagnostics);
        report_others(&parsed.api, &mut diagnostics);
        let (api, params) = with_params(parsed.api);
        let functions = scope(
            profile.language,
            profile.reserved_functions.iter().chain(self.member_names()),
        );
        let (mut models, mut methods) = View::json_rpc(&api, &params, profile, functions, &mut diagnostics);
        if self == Self::Rust && models.has_unchecked_rules() {
            diagnostics.push(
                DiagnosticKind::Unsupported,
                "",
                "the types do not enforce limits such as `minLength`, a `const`, and an `enum` of other values than \
                 strings",
            );
        }
        let environment = environment(profile.language, Some(profile))?;
        let files = profile
            .files
            .iter()
            .map(|file| {
                let code = match file.part {
                    Part::Routes | Part::Handlers => {
                        methods.show(file.part);
                        render(&environment, profile.language, self.template(), &methods)?
                    }
                    part => {
                        models.show(part);
                        profile.render(&models)?
                    }
                };
                Ok(project_file(file, profile.extension, code))
            })
            .collect::<Result<_>>()?;
        Ok(Project {
            files,
            diagnostics: diagnostics.into_vec(),
        })
    }

    const fn template(self) -> &'static str {
        match self {
            Self::Rust => include_str!("templates/json_rpc/rust.jinja"),
            Self::Python(_) => include_str!("templates/json_rpc/python.jinja"),
            Self::TypeScript => include_str!("templates/json_rpc/typescript.jinja"),
            Self::Ruby => include_str!("templates/json_rpc/ruby.jinja"),
        }
    }

    /// Names that a method of the interface must not have, because the code next to it uses them.
    const fn member_names(self) -> &'static [&'static str] {
        match self {
            Self::Python(_) => &["models", "logger", "logging"],
            Self::TypeScript => &["constructor"],
            Self::Ruby => &["raise"],
            Self::Rust => &[],
        }
    }
}

impl Preview {
    pub const ALL: [Self; 2] = [Self::Php, Self::Elixir];

    /// Generate a dispatcher and the handlers of the JSON-RPC methods of `parsed`.
    ///
    /// # Errors
    ///
    /// The same as for [`Backend::json_rpc`].
    pub fn json_rpc(self, parsed: Parsed) -> Result<Project> {
        let mut diagnostics = Diagnostics::from(parsed.diagnostics);
        report_others(&parsed.api, &mut diagnostics);
        diagnostics.push(
            DiagnosticKind::Unsupported,
            "",
            "the code is a preview: the handlers receive decoded JSON, and only missing params are refused",
        );
        let (language, extension, template, files) = self.parts();
        let mut view = RpcView::untyped(&parsed.api, "untyped", Scope::new(language));
        let environment = environment(language, None)?;
        let files = files
            .iter()
            .map(|file| {
                view.show(file.part);
                let code = render(&environment, language, template, &view)?;
                Ok(project_file(file, extension, code))
            })
            .collect::<Result<_>>()?;
        Ok(Project {
            files,
            diagnostics: diagnostics.into_vec(),
        })
    }

    const fn parts(self) -> (Language, &'static str, &'static str, &'static [File]) {
        match self {
            Self::Php => (
                Language::Php,
                "php",
                include_str!("templates/json_rpc/php.jinja"),
                &[File::new("Routes", Part::Routes), File::new("Handlers", Part::Handlers)],
            ),
            Self::Elixir => (
                Language::Elixir,
                "ex",
                include_str!("templates/json_rpc/elixir.jinja"),
                &[File::new("routes", Part::Routes), File::new("handlers", Part::Handlers)],
            ),
        }
    }
}

fn scope<'a>(language: Language, reserved: impl Iterator<Item = &'a &'static str>) -> Scope {
    let mut scope = Scope::new(language);
    for name in reserved {
        scope.reserve(name);
    }
    scope
}

const fn project_file(file: &File, extension: &'static str, code: String) -> ProjectFile {
    ProjectFile {
        name: file.name,
        extension,
        owner: file.part.owner(),
        code,
    }
}

/// An environment in which a template can import the macros that write the types of `models`.
fn environment(language: Language, models: Option<&'static Profile>) -> Result<Environment<'static>> {
    let mut environment = render::environment(language);
    let result = SyntaxConfig::builder()
        .trim_blocks(true)
        .lstrip_blocks(true)
        .keep_trailing_newline(true)
        .build()
        .and_then(|syntax| {
            environment.set_syntax(syntax);
            models.map_or(Ok(()), |profile| environment.add_template(MODELS, profile.template))
        });
    result.map_err(|source| CodegenError::Render {
        language: language.as_str(),
        source,
    })?;
    Ok(environment)
}

fn render(
    environment: &Environment<'static>,
    language: Language,
    template: &'static str,
    view: &RpcView,
) -> Result<String> {
    environment
        .template_from_named_str(language.as_str(), template)
        .and_then(|template| template.render(Value::from_serialize(view)))
        .map_err(|source| CodegenError::Render {
            language: language.as_str(),
            source,
        })
}
