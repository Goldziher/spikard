//! Elixir (rustler) emission for HTTP extension: the application modules, error types and the server
//! configuration.

use super::rewrite::replace_exactly;
use super::service_api::SERVICE_FILE;
use crate::config::HttpExtensionConfig;
use crate::ir::ErrorTypeDef;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::{Context as _, Result};
use minijinja::{Environment, context};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn prefixed_module(module_prefix: &str, module: &str) -> String {
    if module_prefix.is_empty() {
        module.to_owned()
    } else {
        format!("{module_prefix}.{module}")
    }
}

fn emit_error_types(types: &[ErrorTypeDef], module_prefix: &str) -> String {
    if types.is_empty() {
        return String::new();
    }

    let error_module = prefixed_module(module_prefix, "Errors");
    let mut out = format!("defmodule {error_module} do\n");
    out.push_str("  @moduledoc \"\"\"\n");
    out.push_str("  Generated exception types.\n");
    out.push_str("  \"\"\"\n\n");

    for error_type in types {
        let exception_name = &error_type.name;
        let status_code = error_type.http_status.as_u16();
        let doc = if error_type.doc.is_empty() {
            format!("Exception for {}.", error_type.name.to_lowercase())
        } else {
            error_type.doc.clone()
        };

        let escaped_doc = doc.replace('"', "\\\"");
        let _ = writeln!(out, "  defmodule {exception_name} do");
        let _ = writeln!(out, "    @moduledoc \"{escaped_doc}\"");
        out.push_str("    defexception [:message, :status_code, :problem_details]\n\n");
        let _ = writeln!(
            out,
            "    def new(message, status_code \\\\ {status_code}, problem_details \\\\ nil) do"
        );
        out.push_str("      %__MODULE__{\n");
        out.push_str("        message: message,\n");
        out.push_str("        status_code: status_code,\n");
        out.push_str("        problem_details: problem_details\n");
        out.push_str("      }\n");
        out.push_str("    end\n");
        out.push_str("  end\n\n");
    }

    out.push_str("end\n\n");
    out
}

fn module_prefix(api: &ApiSurface) -> String {
    let mut chars = api.crate_name.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().to_string() + chars.as_str())
}

/// Anchor and replacement that add the NIF source directory to a scaffolded lint configuration.
struct LintScope {
    path: &'static str,
    anchor: &'static str,
    replacement: &'static str,
}

/// alef writes its own `service.ex` beside the Rust sources in `native/spikard_nif/src`, which the
/// scaffolded `mix format` and Credo configurations do not cover.
const NIF_SOURCE_LINT_SCOPES: &[LintScope] = &[
    LintScope {
        path: "packages/elixir/.formatter.exs",
        anchor: r#""{config,lib,test}/**/*.{ex,exs}""#,
        replacement: r#""{config,lib,test}/**/*.{ex,exs}", "native/spikard_nif/src/**/*.ex""#,
    },
    LintScope {
        path: "packages/elixir/.credo.exs",
        anchor: "          \"lib/\",\n",
        replacement: "          \"lib/\",\n          \"native/spikard_nif/src/\",\n",
    },
];

/// Extend the scaffolded `.formatter.exs` and `.credo.exs` to the NIF source directory.
///
/// Neither file carries an alef marker, so alef never overwrites the committed copies. This
/// rewrite covers files that are recreated; keep the two in step. Idempotent.
pub fn wire_nif_source_lint_scope(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        for scope in NIF_SOURCE_LINT_SCOPES {
            if file.path == Path::new(scope.path) && !file.content.contains(scope.replacement) {
                file.content = file.content.replacen(scope.anchor, scope.replacement, 1);
            }
        }
    }
}

/// The library root of the NIF crate.
const NIF_LIB: &str = "packages/elixir/native/spikard_nif/src/lib.rs";

/// The declaration of the service module that alef writes into [`NIF_LIB`].
const ALEF_SERVICE_MODULE: &str = "pub mod service;";

/// The replacement for [`ALEF_SERVICE_MODULE`]. The path is [`SERVICE_FILE`].
const SERVICE_MODULE: &str = "#[path = \"service_configured.rs\"]\npub mod service;";

/// The verb functions of `Spikard.App`, which are also the methods that `Spikard.App.route/5` takes.
const VERBS: &[&str] = &[
    "get", "post", "put", "patch", "delete", "head", "options", "connect", "trace",
];

/// The members of [`VERBS`] whose routes can declare a request body.
const VERBS_WITH_BODY: &[&str] = &["post", "put", "patch", "delete"];

const APP_TEMPLATE: &str = include_str!("../templates/rustler/app.ex.jinja");
const REQUEST_TEMPLATE: &str = include_str!("../templates/rustler/request.ex.jinja");
const RESPONSE_HEADERS_TEMPLATE: &str = include_str!("../templates/rustler/response_headers.ex.jinja");
const SERVER_TEMPLATE: &str = include_str!("../templates/rustler/server.ex.jinja");
const SERVICE_TEMPLATE: &str = include_str!("../templates/rustler/service.rs.jinja");

const MIX_PROJECT: &str = "packages/elixir/mix.exs";

/// The line alef scaffolds so that Mix compiles its own `service.ex`.
const NIF_ELIXIRC_PATHS: &str = "\n      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],";

/// Render `Spikard.App`, `Spikard.Request`, `Spikard.ResponseHeaders` and `Spikard.Server`.
fn emit_app() -> Result<Vec<GeneratedFile>> {
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .context("failed to configure the template syntax")?,
    );
    [
        ("packages/elixir/lib/spikard/app.ex", APP_TEMPLATE),
        ("packages/elixir/lib/spikard/request.ex", REQUEST_TEMPLATE),
        (
            "packages/elixir/lib/spikard/response_headers.ex",
            RESPONSE_HEADERS_TEMPLATE,
        ),
        ("packages/elixir/lib/spikard/server.ex", SERVER_TEMPLATE),
    ]
    .into_iter()
    .map(|(path, template)| {
        let content = env
            .render_str(
                template,
                context! { verbs => VERBS.to_vec(), verbs_with_body => VERBS_WITH_BODY.to_vec() },
            )
            .with_context(|| format!("failed to render {path}"))?;
        Ok(GeneratedFile {
            path: PathBuf::from(path),
            content,
            generated_header: true,
        })
    })
    .collect()
}

/// Add the service NIFs that `Spikard.Server` uses, and compile them in place of alef's.
///
/// alef's own glue shares one process between the requests of a route, keeps a dirty scheduler while the
/// server runs and waits forever for a handler that died. alef still writes it to `service.rs`, but no
/// crate compiles that file. alef also writes a `service.ex` beside it, which defines its own
/// `Spikard.App`; [`rewrite_mix_project`] keeps that file out of the Mix project.
///
/// # Errors
///
/// Returns an error if `lib.rs` does not declare the service module exactly once.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    let lib = Path::new(NIF_LIB);
    replace_exactly(files, lib, ALEF_SERVICE_MODULE, SERVICE_MODULE, 1)?;
    files.push(GeneratedFile {
        path: lib.with_file_name(SERVICE_FILE),
        content: SERVICE_TEMPLATE.to_owned(),
        generated_header: true,
    });
    Ok(())
}

/// The last dependency that alef scaffolds, up to its version.
const LAST_DEPENDENCY: &str = "      {:ex_doc, ";

const DIALYXIR: &str = "      {:dialyxir, \"~> 1.4\", only: [:dev, :test], runtime: false},\n";

/// The first line of the scaffolded package description.
const PACKAGE_LICENSES: &str = "      licenses: [";

const PACKAGE_EXCLUDES: &str = "      exclude_patterns: [\"native/spikard_nif/src/service.ex\"],\n";

/// Rewrite the scaffolded Mix project.
///
/// alef writes its own `service.ex` into the NIF source directory. It defines a second
/// `Spikard.App`, so this compiles only `lib` and leaves that file out of the Hex package. Adds
/// Dialyxir for `mix dialyzer`. Does nothing when `files` holds no `mix.exs`.
///
/// # Errors
///
/// Returns an error if the scaffolded `mix.exs` has an unknown form.
pub fn rewrite_mix_project(files: &mut [GeneratedFile]) -> Result<()> {
    let project = Path::new(MIX_PROJECT);
    if files.iter().any(|file| file.path == project) {
        replace_exactly(files, project, NIF_ELIXIRC_PATHS, "", 1)?;
        let licenses = format!("{PACKAGE_EXCLUDES}{PACKAGE_LICENSES}");
        replace_exactly(files, project, PACKAGE_LICENSES, &licenses, 1)?;
        let dependencies = format!("{DIALYXIR}{LAST_DEPENDENCY}");
        replace_exactly(files, project, LAST_DEPENDENCY, &dependencies, 1)?;
    }
    Ok(())
}

/// Emit Elixir HTTP extension files.
///
/// # Errors
///
/// Returns an error if template rendering fails.
pub fn emit(api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let mut files = emit_app()?;
    let prefix = module_prefix(api);

    let _ = &cfg.lifecycle_hooks;

    let errors_content = emit_error_types(&cfg.error_types, &prefix);
    if !errors_content.is_empty() {
        files.push(GeneratedFile {
            path: PathBuf::from("packages/elixir/lib/errors.ex"),
            content: errors_content,
            generated_header: true,
        });
    }

    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{
        ALEF_SERVICE_MODULE, NIF_LIB, SERVICE_TEMPLATE, VERBS, VERBS_WITH_BODY, emit_app, rewrite_mix_project,
        transform, wire_nif_source_lint_scope,
    };
    use crate::emit::service_api::{SERVICE_FILE, crate_config, render_named};
    use alef::cli::pipeline::diff_files_with_sync;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    const COMMITTED_FORMATTER: &str = include_str!("../../../../packages/elixir/.formatter.exs");
    const COMMITTED_CREDO: &str = include_str!("../../../../packages/elixir/.credo.exs");

    /// `.formatter.exs` as alef scaffolds it.
    const STOCK_FORMATTER: &str = r#"[
  import_deps: [:rustler],
  inputs: ["{mix,.formatter}.exs", "{config,lib,test}/**/*.{ex,exs}"],
  line_length: 140
]
"#;

    fn wire(path: &str, content: &str) -> String {
        let mut files = vec![GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }];
        wire_nif_source_lint_scope(&mut files);
        files.remove(0).content
    }

    #[test]
    fn stock_formatter_is_rewritten_to_the_committed_file() {
        assert_eq!(
            wire("packages/elixir/.formatter.exs", STOCK_FORMATTER),
            COMMITTED_FORMATTER
        );
    }

    #[test]
    fn credo_scope_gains_the_nif_source_directory() {
        let nif_entry = "          \"native/spikard_nif/src/\",\n";
        let stock = COMMITTED_CREDO.replace(nif_entry, "");
        assert_ne!(stock, COMMITTED_CREDO, "the committed file must list the NIF sources");
        assert_eq!(wire("packages/elixir/.credo.exs", &stock), COMMITTED_CREDO);
    }

    /// alef reads the key variable `__alef_key` in the map encoder of a struct, which Elixir warns about. It writes
    /// the struct modules in a stage that no extension hook reaches, so a text replacement of `alef.toml` renames it.
    #[test]
    fn the_replacements_of_alef_toml_name_the_map_keys() {
        const MODULE: &str = "packages/elixir/lib/spikard/open_api_config.ex";
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for entry in std::fs::read_dir(root.join("packages/elixir/lib/spikard")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|extension| extension == "ex") {
                let content = std::fs::read_to_string(&path).unwrap();
                assert!(!content.contains("__alef_key"), "{}", path.display());
            }
        }

        let committed = std::fs::read_to_string(root.join(MODULE)).unwrap();
        let rendered = committed.replace("alef_key", "__alef_key");
        assert_ne!(rendered, committed, "{MODULE} no longer encodes a map");
        let files = [(
            Language::Elixir,
            vec![GeneratedFile {
                path: PathBuf::from(MODULE),
                content: rendered,
                generated_header: false,
            }],
        )];
        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        assert_eq!(
            diff_files_with_sync(&files, &root, &config).unwrap(),
            Vec::<String>::new()
        );
    }

    #[test]
    fn extended_files_are_left_unchanged() {
        assert_eq!(
            wire("packages/elixir/.formatter.exs", COMMITTED_FORMATTER),
            COMMITTED_FORMATTER
        );
        assert_eq!(wire("packages/elixir/.credo.exs", COMMITTED_CREDO), COMMITTED_CREDO);
    }

    fn entrypoint(method: &str, kind: EntrypointKind) -> EntrypointDef {
        EntrypointDef {
            method: method.to_owned(),
            kind,
            is_async: matches!(kind, EntrypointKind::Run),
            params: Vec::new(),
            return_type: TypeRef::Unit,
            error_type: None,
            doc: String::new(),
        }
    }

    fn surface_with_app() -> ApiSurface {
        ApiSurface {
            crate_name: "spikard".to_owned(),
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: MethodDef {
                    name: "new".to_owned(),
                    is_static: true,
                    ..MethodDef::default()
                },
                configurators: Vec::new(),
                registrations: Vec::new(),
                entrypoints: vec![
                    entrypoint("run", EntrypointKind::Run),
                    entrypoint("into_router", EntrypointKind::Finalize),
                ],
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    fn library(content: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: PathBuf::from(NIF_LIB),
            content: content.to_owned(),
            generated_header: true,
        }]
    }

    /// The signature of every NIF in `source`.
    fn nifs(source: &str) -> Vec<&str> {
        source
            .split("#[rustler::nif")
            .skip(1)
            .map(|nif| {
                let start = nif.find("pub fn ").unwrap() + "pub fn ".len();
                let end = start + nif[start..].find(" -> ").unwrap();
                &nif[start..end]
            })
            .collect()
    }

    #[test]
    fn the_library_compiles_the_service_nifs_of_this_extension() {
        let mut files = library(&format!("mod other;\n{ALEF_SERVICE_MODULE}\nfn on_load() {{}}\n"));
        transform(&surface_with_app(), &mut files).unwrap();

        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0].content,
            format!("mod other;\n#[path = \"{SERVICE_FILE}\"]\npub mod service;\nfn on_load() {{}}\n")
        );
        assert_eq!(files[1].path, Path::new(NIF_LIB).with_file_name(SERVICE_FILE));
        assert_eq!(files[1].content, SERVICE_TEMPLATE);
    }

    #[test]
    fn a_surface_without_services_keeps_the_library() {
        let mut files = library("mod other;\n");
        transform(&ApiSurface::default(), &mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, "mod other;\n");
    }

    #[test]
    fn a_library_without_the_service_module_is_an_error() {
        let mut files = library("mod other;\n");
        let error = transform(&surface_with_app(), &mut files).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with(&format!("{NIF_LIB}: expected 1 occurrences")),
            "{error}"
        );
        assert_eq!(files.len(), 1);
    }

    /// A library that exports a NIF which `native.ex` does not declare fails to load. alef declares the NIFs
    /// that its own glue defines.
    #[test]
    fn alef_declares_every_service_nif() {
        let api = surface_with_app();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let alef_glue = render_named(&api, Language::Elixir, &config, "service.rs")
            .unwrap()
            .content;

        assert_eq!(
            nifs(&alef_glue),
            [
                "complete_trait_call(reply_id: u64, response_json: String)",
                "app_run(registrations: rustler::Term<'_>)",
                "app_into_router(registrations: rustler::Term<'_>)",
            ]
        );
        assert_eq!(
            nifs(SERVICE_TEMPLATE),
            [
                "complete_trait_call(reply: ResourceArc<Reply>, response_json: Option<String>)",
                "app_run(command: Term<'_>)",
                // rustler passes the environment, so the arity is 1.
                "app_into_router(env: Env<'_>, arguments: (Vec<RouteEntry>, Option<String>))",
            ]
        );
    }

    /// The messages and commands are tuples that no compiler compares.
    #[test]
    fn the_server_module_and_the_nifs_use_the_same_messages() {
        let server = module("server.ex");
        for (elixir, rust) in [
            (
                "def handle_info({:spikard_call, call, reply, handler, request_json}, state)",
                "(atoms::spikard_call(), call, reply, handler, request_json)",
            ),
            (
                "def handle_info({:spikard_cancel, call}, ",
                "(atoms::spikard_cancel(), self.call)",
            ),
            (
                "def handle_info({:spikard_failed, reason}, state)",
                "(atoms::spikard_failed(), error.to_string())",
            ),
            ("{:error, {_reason, true}} when", "(reason, address_in_use)\n"),
            (
                "def handle_info({:spikard_stopped, reason}, state)",
                "(atoms::spikard_stopped(), reason)",
            ),
            (
                "start_listener({:start, self(), routes, config, handle_signals})",
                "let (tag, server, routes, config_json, handle_signals) =",
            ),
            (
                "Native.app_run({:stop, state.listener})",
                "command.decode::<(Atom, ResourceArc<RunningServer>)>()",
            ),
        ] {
            assert_eq!(server.matches(elixir).count(), 1, "{elixir}");
            assert_eq!(SERVICE_TEMPLATE.matches(rust).count(), 1, "{rust}");
        }
    }

    fn module(file_name: &str) -> String {
        emit_app()
            .unwrap()
            .into_iter()
            .find(|file| file.path == Path::new("packages/elixir/lib/spikard").join(file_name))
            .unwrap()
            .content
    }

    fn app_module() -> String {
        module("app.ex")
    }

    #[test]
    fn the_app_module_passes_on_its_routes_handlers_and_configuration() {
        let module = app_module();
        for text in [
            "    {Enum.with_index(refs), List.to_tuple(handlers), encode_config(app.config)}\n",
            "    app |> definition() |> Server.start_link(opts)\n",
            "    case app |> definition() |> Server.run(@shutdown_ms) do\n",
            "    Native.app_into_router({routes, config})\n",
            "    |> drop_unset()\n",
        ] {
            assert_eq!(module.matches(text).count(), 1, "{text}");
        }
    }

    #[test]
    fn every_verb_takes_the_path_the_handler_and_the_options() {
        let module = app_module();
        for verb in VERBS {
            let definition = format!(
                "  def {verb}(app, path, handler, opts \\\\ []), do: route(app, :{verb}, path, handler, opts)\n"
            );
            assert_eq!(module.matches(&definition).count(), 1, "{verb}");
        }
        let definition = "  def route(%__MODULE__{} = app, method, path, handler, opts \\\\ []) when is_binary(path) and is_function(handler, 1) do\n";
        assert_eq!(module.matches(definition).count(), 1);
    }

    #[test]
    fn the_methods_with_a_body_are_a_part_of_the_verbs() {
        assert!(VERBS_WITH_BODY.iter().all(|verb| VERBS.contains(verb)));
        let module = app_module();
        assert_eq!(
            module
                .matches("  @methods_with_body [:post, :put, :patch, :delete]\n")
                .count(),
            1
        );
        assert_eq!(
            module
                .matches("  Only POST, PUT, PATCH, DELETE accept `body` and `files`.\n")
                .count(),
            1
        );
    }

    #[test]
    fn every_public_function_has_a_doc_and_a_spec() {
        // `Spikard.Server` is internal.
        for file in emit_app()
            .unwrap()
            .iter()
            .filter(|file| !file.path.ends_with("server.ex"))
        {
            let lines: Vec<&str> = file.content.lines().collect();
            let mut functions = Vec::new();
            for (index, line) in lines.iter().enumerate() {
                // Functions of nested modules are indented deeper and are not part of the API.
                let Some(definition) = line.strip_prefix("  def ") else {
                    continue;
                };
                let name = definition.split(['(', ',']).next().unwrap();
                assert!(
                    lines[index - 1].starts_with(&format!("  @spec {name}(")),
                    "{name} needs a @spec"
                );
                assert!(
                    matches!(lines[index - 2], "  \"\"\"" | "  @doc false"),
                    "{name} needs a @doc"
                );
                assert!(!name.ends_with("_decorator"));
                functions.push(name);
            }
            if file.path.ends_with("app.ex") {
                assert!(VERBS.iter().all(|verb| functions.contains(verb)));
                assert_eq!(functions.len(), VERBS.len() + 7);
            } else if file.path.ends_with("request.ex") {
                assert_eq!(
                    functions,
                    ["path_param", "query_param", "header", "cookie", "from_native"]
                );
            } else {
                assert_eq!(functions, ["set_header", "set_cookie"]);
            }
        }
    }

    fn mix_project(content: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: PathBuf::from("packages/elixir/mix.exs"),
            content: content.to_owned(),
            generated_header: true,
        }]
    }

    #[test]
    fn the_mix_project_leaves_out_the_alef_service_module() {
        let mut files = mix_project(
            "      elixir: \"~> 1.17\",\n      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],\n      \
             licenses: [\"MIT\"],\n      {:ex_doc, \"~> 0.40\"}\n",
        );
        rewrite_mix_project(&mut files).unwrap();
        assert_eq!(
            files[0].content,
            "      elixir: \"~> 1.17\",\n      \
             exclude_patterns: [\"native/spikard_nif/src/service.ex\"],\n      \
             licenses: [\"MIT\"],\n      \
             {:dialyxir, \"~> 1.4\", only: [:dev, :test], runtime: false},\n      \
             {:ex_doc, \"~> 0.40\"}\n"
        );
    }

    #[test]
    fn a_mix_project_without_the_nif_source_directory_is_an_error() {
        let mut files = mix_project("      elixir: \"~> 1.17\",\n      deps: deps()\n");
        let error = rewrite_mix_project(&mut files).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("packages/elixir/mix.exs: expected 1 occurrences")
        );
    }

    #[test]
    fn a_scaffold_without_a_mix_project_is_left_unchanged() {
        let content = "      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],\n";
        let mut files = vec![GeneratedFile {
            path: PathBuf::from("packages/elixir/.formatter.exs"),
            content: format!("[\n{content}]\n"),
            generated_header: false,
        }];
        rewrite_mix_project(&mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, format!("[\n{content}]\n"));
    }
}
