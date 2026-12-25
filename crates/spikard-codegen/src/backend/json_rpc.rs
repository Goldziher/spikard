//! JSON-RPC methods as source code.
//!
//! The generated routes hold a dispatcher that owns the JSON-RPC envelope: it answers batches and
//! notifications, checks the params and turns the typed error of a handler into the error of the
//! answer. It does not register the methods with the JSON-RPC router of the runtime, because that one
//! gives a handler no way to answer with an error code of its own.

use super::view::View;
use super::view::json_rpc::{RpcView, report_others, with_params};
use super::{File, Part, Profile, Project, ProjectFile, render_template};
use crate::error::Result;
use crate::escape::{Language, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics, Parsed};

/// How a language writes the methods of a JSON-RPC document.
pub(super) struct Methods {
    /// Writes every file but the models, which come from the template of the profile.
    pub(super) template: &'static str,
    pub(super) files: &'static [File],
    /// Names that a method of the interface must not have, because the code next to it uses them.
    pub(super) reserved_functions: &'static [&'static str],
}

/// A language whose JSON-RPC code is a preview. Its handlers receive decoded JSON, without models.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Preview {
    /// A dispatcher class. The code that serves it over HTTP is up to the user.
    Php,
    /// A dispatcher module. The code that serves it over HTTP is up to the user.
    Elixir,
}

const PHP_FILES: &[File] = &[File::new("Routes", Part::Routes), File::new("Handlers", Part::Handlers)];
const ELIXIR_FILES: &[File] = &[File::new("routes", Part::Routes), File::new("handlers", Part::Handlers)];

/// The models, a dispatcher and the handlers of the JSON-RPC methods of `parsed`.
///
/// The dispatcher states an interface with one member for every method. The handlers belong to the
/// user. Until a method is implemented, it answers with a JSON-RPC error.
pub(super) fn project(profile: &Profile, parsed: Parsed) -> Result<Project> {
    let mut diagnostics = Diagnostics::from(parsed.diagnostics);
    report_others(&parsed.api, &mut diagnostics);
    let (api, params) = with_params(parsed.api);
    let Methods {
        template,
        files,
        reserved_functions,
    } = profile.json_rpc;
    let mut functions = Scope::new(profile.language);
    for name in profile.reserved_functions.iter().chain(reserved_functions) {
        functions.reserve(name);
    }
    let (mut models, mut methods) = View::json_rpc(&api, &params, profile, functions, &mut diagnostics);
    if profile.language == Language::Rust && models.has_unchecked_rules() {
        diagnostics.push(
            DiagnosticKind::Unsupported,
            "",
            "the types do not enforce limits such as `minLength`, a `const`, and an `enum` of other values than \
             strings",
        );
    }
    let files = files
        .iter()
        .map(|file| {
            let code = if file.part == Part::Models {
                models.show(file.part);
                profile.render(&models, profile.template)?
            } else {
                methods.show(file.part);
                profile.render(&methods, template)?
            };
            Ok(project_file(file, profile.extension, code))
        })
        .collect::<Result<_>>()?;
    Ok(Project {
        files,
        diagnostics: diagnostics.into_vec(),
    })
}

impl Preview {
    pub const ALL: [Self; 2] = [Self::Php, Self::Elixir];

    /// Generate a dispatcher and the handlers of the JSON-RPC methods of `parsed`.
    ///
    /// # Errors
    ///
    /// The same as for [`Backend::project`](super::Backend::project).
    pub fn json_rpc(self, parsed: Parsed) -> Result<Project> {
        let mut diagnostics = Diagnostics::from(parsed.diagnostics);
        report_others(&parsed.api, &mut diagnostics);
        diagnostics.push(
            DiagnosticKind::Unsupported,
            "",
            "the code is a preview: the handlers receive decoded JSON, and only missing params are refused",
        );
        let (language, extension, template, files) = self.parts();
        let mut view = RpcView::untyped(&parsed.api, Scope::new(language));
        let files = files
            .iter()
            .map(|file| {
                view.show(file.part);
                let code = render_template(language, &view, template)?;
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
                PHP_FILES,
            ),
            Self::Elixir => (
                Language::Elixir,
                "ex",
                include_str!("templates/json_rpc/elixir.jinja"),
                ELIXIR_FILES,
            ),
        }
    }
}

const fn project_file(file: &File, extension: &'static str, code: String) -> ProjectFile {
    ProjectFile {
        name: file.name,
        extension,
        owner: file.part.owner(),
        code,
    }
}
