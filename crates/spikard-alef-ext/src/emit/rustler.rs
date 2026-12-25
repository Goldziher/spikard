//! Elixir (rustler) emission for HTTP extension: the application modules, error types and the server
//! configuration.

use super::rewrite::replace_exactly;
use super::service_api::take_over;
use crate::config::HttpExtensionConfig;
use crate::ir::ErrorTypeDef;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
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

/// The Rust service glue this extension rewrites; see [`take_over`].
const NIF_SERVICE: &str = "packages/elixir/native/spikard_nif/src/service_configured.rs";

/// The verb functions of `Spikard.App`, which are also the methods that `Spikard.App.route/5` takes.
const VERBS: &[&str] = &[
    "get", "post", "put", "patch", "delete", "head", "options", "connect", "trace",
];

/// The members of [`VERBS`] whose routes can declare a request body.
const VERBS_WITH_BODY: &[&str] = &["post", "put", "patch", "delete"];

const APP_TEMPLATE: &str = include_str!("../templates/rustler/app.ex.jinja");
const REQUEST_TEMPLATE: &str = include_str!("../templates/rustler/request.ex.jinja");

const MIX_PROJECT: &str = "packages/elixir/mix.exs";

/// The line alef scaffolds so that Mix compiles its own `service.ex`.
const NIF_ELIXIRC_PATHS: &str = "\n      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],";

const NIF_STATIC: &str = "static REPLY_ID_COUNTER: AtomicU64 = AtomicU64::new(0);\n";

/// Rust helpers that turn the JSON from `Spikard.App` into a `ServerConfig`.
///
/// `serde_json` does not name the field an error belongs to. Every option has a default, so parsing
/// the options one at a time finds it.
const SERVER_CONFIG: &str = r#"
/// Parse the server configuration, or return the default when there is none.
fn server_config(json: Option<&str>) -> NifResult<spikard::ServerConfig> {
    let Some(json) = json else {
        return Ok(spikard::ServerConfig::default());
    };
    serde_json::from_str(json).map_err(|error| {
        let reason = invalid_option(json).unwrap_or_else(|| error.to_string());
        NifError::RaiseTerm(Box::new(format!("invalid server configuration: {reason}")))
    })
}

/// Name the first option that does not parse, with the reason.
fn invalid_option(json: &str) -> Option<String> {
    let options: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json).ok()?;
    options.into_iter().find_map(|(name, value)| {
        let option = serde_json::Value::Object(std::iter::once((name.clone(), value)).collect());
        let error = serde_json::from_value::<spikard::ServerConfig>(option).err()?;
        Some(format!("{name}: {error}"))
    })
}
"#;

const REGISTRATIONS_DOC: &str = "/// - `registrations` — Elixir list of `{method_name, metadata, handler}` tuples\n";

/// Describes the argument that [`PARSE_CONFIG`] accepts. The next line of alef's text explains
/// `handler`.
const REGISTRATIONS_AND_CONFIG_DOC: &str =
    "/// - `registrations` — `{registrations, config_json}`, or only the list to use the default configuration.
///   `config_json` is the server configuration as JSON, or `nil`. `registrations` is an
///   Elixir list of `{method_name, metadata, handler}` tuples
";

const PARSE_REGISTRATIONS: &str = "    // Parse registrations from Elixir term\n";

/// Splits the argument of an entrypoint NIF. The arity stays 1, because alef declares it in
/// `native.ex`, which no extension hook sees, and a NIF with another arity fails to load.
const PARSE_CONFIG: &str =
    "    // `Spikard.App` sends `{registrations, config_json}`. A bare list keeps the default configuration.
    let (registrations, config_json): (rustler::Term<'_>, Option<String>) = if registrations.is_tuple() {
        registrations.decode()?
    } else {
        (registrations, None)
    };
    let config = server_config(config_json.as_deref())?;

";

const BUILD_OWNER: &str =
    "    // Build the service owner from its constructor\n    let mut owner = spikard::App::new();\n";

const BUILD_CONFIGURED_OWNER: &str =
    "    // Build the service owner from its constructor\n    let mut owner = spikard::App::new().config(config);\n";

/// Render `Spikard.App` and `Spikard.Request`.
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
    ]
    .into_iter()
    .map(|(path, template)| {
        let content = env
            .render_str(
                template,
                context! { verbs => VERBS, verbs_with_body => VERBS_WITH_BODY },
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

/// Make the entrypoint NIFs apply the server configuration that `Spikard.App` sends.
///
/// alef writes `service.rs` in a later stage that calls no extension hook, so this adds a rewritten
/// copy. alef also writes a `service.ex` beside it, which defines its own `Spikard.App`;
/// [`rewrite_mix_project`] keeps that file out of the Mix project.
///
/// # Errors
///
/// Returns an error if alef renders no service glue or if its text has an unknown form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    take_over(api, Language::Elixir, files)?;
    apply_config(api, files)
}

/// Build the app of every entrypoint in [`NIF_SERVICE`] with the configuration.
fn apply_config(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let entrypoints: usize = api.services.iter().map(|service| service.entrypoints.len()).sum();

    let nif = Path::new(NIF_SERVICE);
    replace_exactly(files, nif, NIF_STATIC, &format!("{NIF_STATIC}{SERVER_CONFIG}\n"), 1)?;
    replace_exactly(files, nif, REGISTRATIONS_DOC, REGISTRATIONS_AND_CONFIG_DOC, entrypoints)?;
    let parse = format!("{PARSE_CONFIG}{PARSE_REGISTRATIONS}");
    replace_exactly(files, nif, PARSE_REGISTRATIONS, &parse, entrypoints)?;
    replace_exactly(files, nif, BUILD_OWNER, BUILD_CONFIGURED_OWNER, entrypoints)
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
        NIF_SERVICE, VERBS, VERBS_WITH_BODY, apply_config, emit_app, rewrite_mix_project, wire_nif_source_lint_scope,
    };
    use crate::emit::service_api::{SERVICE_FILE, crate_config, render_named};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    const COMMITTED_FORMATTER: &str = include_str!("../../../../packages/elixir/.formatter.exs");
    const COMMITTED_CREDO: &str = include_str!("../../../../packages/elixir/.credo.exs");

    /// `.formatter.exs` as alef 1.0.3 scaffolds it.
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

    /// What alef renders for `surface_with_app`, at the path `transform` gives the copy.
    fn rendered_service_glue() -> Vec<GeneratedFile> {
        let api = surface_with_app();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let mut glue = render_named(&api, Language::Elixir, &config, "service.rs").unwrap();
        glue.path.set_file_name(SERVICE_FILE);
        vec![glue]
    }

    #[test]
    fn every_entrypoint_builds_the_app_with_the_configuration() {
        let mut files = rendered_service_glue();
        apply_config(&surface_with_app(), &mut files).unwrap();
        let glue = &files[0];

        assert_eq!(glue.path, Path::new(NIF_SERVICE));
        assert_eq!(glue.content.matches("fn server_config(").count(), 1);
        assert_eq!(glue.content.matches("let config = server_config(").count(), 2);
        assert_eq!(glue.content.matches("spikard::App::new().config(config);").count(), 2);
        assert_eq!(glue.content.matches("spikard::App::new();").count(), 0);
        assert_eq!(
            glue.content
                .matches("(registrations: rustler::Term<'_>) -> NifResult<Atom>")
                .count(),
            2,
            "native.ex declares both NIFs with one argument"
        );
        assert_eq!(
            glue.content
                .matches("/// - `registrations` — `{registrations, config_json}`, or only the list")
                .count(),
            2,
            "both NIFs document the argument they accept"
        );
    }

    fn app_module() -> String {
        emit_app()
            .unwrap()
            .into_iter()
            .find(|file| file.path == Path::new("packages/elixir/lib/spikard/app.ex"))
            .unwrap()
            .content
    }

    #[test]
    fn the_app_module_sends_its_configuration_to_both_nifs() {
        let module = app_module();
        for nif in ["app_run", "app_into_router"] {
            let call = format!("do: Native.{nif}(native_arguments(app))\n");
            assert_eq!(module.matches(&call).count(), 1, "{nif} must receive the configuration");
        }
        assert_eq!(
            module
                .matches("do: {app.registrations, encode_config(app.config)}\n")
                .count(),
            1
        );
        assert_eq!(module.matches("    |> drop_unset()\n").count(), 1);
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
        let definition =
            "  def route(%__MODULE__{} = app, method, path, handler, opts \\\\ []) when is_binary(path) do\n";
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
        for file in emit_app().unwrap() {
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
                assert_eq!(functions.len(), VERBS.len() + 5);
            } else {
                assert_eq!(
                    functions,
                    ["path_param", "query_param", "header", "cookie", "from_native"]
                );
            }
        }
    }

    #[test]
    fn unknown_service_glue_is_an_error() {
        let mut files = rendered_service_glue();
        files[0].content = "mod atoms {}\n".to_owned();
        let error = apply_config(&surface_with_app(), &mut files).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with(&format!("{NIF_SERVICE}: expected 1 occurrences")),
            "{error}"
        );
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
