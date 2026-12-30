//! Elixir (rustler) emission for HTTP extension: error types and the server configuration.

use super::rewrite::replace_exactly;
use super::service_api::{render_file, take_over};
use crate::config::HttpExtensionConfig;
use crate::ir::ErrorTypeDef;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;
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

/// The name alef gives the Elixir service module.
const ALEF_SERVICE_MODULE: &str = "service.ex";

/// The Elixir service module this extension rewrites.
const SERVICE_MODULE: &str = "packages/elixir/lib/service.ex";

const MIX_PROJECT: &str = "packages/elixir/mix.exs";

/// The line alef scaffolds so that Mix compiles its own `service.ex`.
const NIF_ELIXIRC_PATHS: &str = "\n      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],";

const NIF_STATIC: &str = "static REPLY_ID_COUNTER: AtomicU64 = AtomicU64::new(0);\n";

/// Rust helpers that turn the JSON from [`ENCODE_CONFIG`] into a `ServerConfig`.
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

const CALL_NIF: &str = "(self.registrations)\n  end\n";

const CALL_NIF_WITH_CONFIG: &str = "({self.registrations, encode_config(self.config)})
  rescue
    error in ErlangError -> reraise_config_error(error, __STACKTRACE__)
  end\n";

const HANDLER_MODULE: &str = "  # GenServer for dispatching trait_call messages from Rust.\n";

/// Elixir helpers that encode the configuration without its `nil` options.
///
/// serde uses a field's default for a missing key, but rejects `null` unless the field is an
/// `Option`. The value of `asyncapi.spec` is a JSON document of the user, where `null` has a meaning.
const ENCODE_CONFIG: &str = r#"  # Unset options are left out at every level, so the core supplies their defaults.
  defp encode_config(nil), do: nil

  defp encode_config(config) do
    config
    |> Jason.encode!()
    |> Jason.decode!()
    |> drop_unset()
    |> Jason.encode!()
  end

  # The AsyncAPI document belongs to the user, so its nulls are kept.
  defp drop_unset(%{"spec" => spec} = options) do
    options |> Map.delete("spec") |> drop_unset() |> Map.put("spec", spec)
  end

  defp drop_unset(%{} = options) do
    for {name, value} <- options, not is_nil(value), into: %{}, do: {name, drop_unset(value)}
  end

  defp drop_unset(values) when is_list(values), do: Enum.map(values, &drop_unset/1)
  defp drop_unset(value), do: value

  # An invalid server configuration is an argument error.
  defp reraise_config_error(%ErlangError{original: "invalid server configuration: " <> _} = error, trace),
    do: reraise(ArgumentError, [message: error.original], trace)

  defp reraise_config_error(error, trace), do: reraise(error, trace)

"#;

/// Make `Spikard.App.run/1` and `Spikard.App.into_router/1` apply the server configuration.
///
/// alef writes `service.rs` and `service.ex` in a later stage that calls no extension hook, so this
/// adds a rewritten copy of each. The copy of `service.ex` goes to `packages/elixir/lib`;
/// [`compile_lib_only`] keeps alef's own file out of the Mix project.
///
/// # Errors
///
/// Returns an error if alef renders no service files or if their text has an unknown form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    take_over(api, Language::Elixir, files)?;
    let mut module = render_file(api, Language::Elixir, ALEF_SERVICE_MODULE)?;
    module.path = PathBuf::from(SERVICE_MODULE);
    files.push(module);
    apply_config(api, files)
}

/// Pass the configuration through [`SERVICE_MODULE`] and [`NIF_SERVICE`].
fn apply_config(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let entrypoints: usize = api.services.iter().map(|service| service.entrypoints.len()).sum();

    let nif = Path::new(NIF_SERVICE);
    replace_exactly(files, nif, NIF_STATIC, &format!("{NIF_STATIC}{SERVER_CONFIG}\n"), 1)?;
    replace_exactly(files, nif, REGISTRATIONS_DOC, REGISTRATIONS_AND_CONFIG_DOC, entrypoints)?;
    let parse = format!("{PARSE_CONFIG}{PARSE_REGISTRATIONS}");
    replace_exactly(files, nif, PARSE_REGISTRATIONS, &parse, entrypoints)?;
    replace_exactly(files, nif, BUILD_OWNER, BUILD_CONFIGURED_OWNER, entrypoints)?;

    let module = Path::new(SERVICE_MODULE);
    replace_exactly(files, module, CALL_NIF, CALL_NIF_WITH_CONFIG, entrypoints)?;
    let handler = format!("{ENCODE_CONFIG}{HANDLER_MODULE}");
    replace_exactly(files, module, HANDLER_MODULE, &handler, 1)
}

/// Compile only `lib` in the scaffolded Mix project.
///
/// alef adds the NIF source directory for its own `service.ex`, which defines the same modules as
/// the copy [`transform`] adds. Does nothing when `files` holds no `mix.exs`.
///
/// # Errors
///
/// Returns an error if the scaffolded `mix.exs` does not list the NIF source directory exactly once.
pub fn compile_lib_only(files: &mut [GeneratedFile]) -> Result<()> {
    let project = Path::new(MIX_PROJECT);
    if files.iter().any(|file| file.path == project) {
        replace_exactly(files, project, NIF_ELIXIRC_PATHS, "", 1)?;
    }
    Ok(())
}

/// Emit Elixir HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let mut files = Vec::new();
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
    use super::{NIF_SERVICE, SERVICE_MODULE, apply_config, compile_lib_only, wire_nif_source_lint_scope};
    use crate::emit::service_api::{SERVICE_FILE, crate_config, render_named};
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

    /// What alef renders for `surface_with_app`, at the paths `transform` gives the copies.
    fn rendered_service_files() -> Vec<GeneratedFile> {
        let api = surface_with_app();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let mut glue = render_named(&api, Language::Elixir, &config, "service.rs").unwrap();
        glue.path.set_file_name(SERVICE_FILE);
        let mut module = render_named(&api, Language::Elixir, &config, "service.ex").unwrap();
        module.path = PathBuf::from(SERVICE_MODULE);
        vec![glue, module]
    }

    #[test]
    fn every_entrypoint_builds_the_app_with_the_configuration() {
        let mut files = rendered_service_files();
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

    #[test]
    fn the_service_module_sends_its_configuration_to_both_nifs() {
        let mut files = rendered_service_files();
        apply_config(&surface_with_app(), &mut files).unwrap();
        let module = &files[1].content;

        for nif in ["app_run", "app_into_router"] {
            let call = format!("    Native.{nif}({{self.registrations, encode_config(self.config)}})\n");
            assert_eq!(module.matches(&call).count(), 1, "{nif} must receive the configuration");
        }
        assert_eq!(module.matches("defp encode_config(config) do").count(), 1);
        assert_eq!(module.matches("    |> drop_unset()\n").count(), 1);
        assert_eq!(
            module.matches("error in ErlangError -> reraise_config_error(").count(),
            2,
            "both entrypoints raise ArgumentError for an invalid configuration"
        );
    }

    #[test]
    fn an_unknown_service_module_is_an_error() {
        let mut files = rendered_service_files();
        files[1].content = "defmodule Spikard.App do\nend\n".to_owned();
        let error = apply_config(&surface_with_app(), &mut files).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("packages/elixir/lib/service.ex: expected 2 occurrences"),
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
    fn the_mix_project_compiles_only_lib() {
        let mut files = mix_project(
            "      elixir: \"~> 1.17\",\n      elixirc_paths: [\"lib\", \"native/spikard_nif/src\"],\n      deps: deps()\n",
        );
        compile_lib_only(&mut files).unwrap();
        assert_eq!(files[0].content, "      elixir: \"~> 1.17\",\n      deps: deps()\n");
    }

    #[test]
    fn a_mix_project_without_the_nif_source_directory_is_an_error() {
        let mut files = mix_project("      elixir: \"~> 1.17\",\n      deps: deps()\n");
        let error = compile_lib_only(&mut files).unwrap_err();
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
        compile_lib_only(&mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, format!("[\n{content}]\n"));
    }
}
