//! spikard-alef-ext — Alef HTTP extension for the spikard polyglot framework.
//!
//! This crate implements [`alef::Extension`] for spikard. It emits the ergonomic
//! `App` layers and, from `spikard-http.toml`, the Ruby and Elixir error classes
//! (`error_types`) and the Go native archive names (`go_native`). Lifecycle hooks and
//! WebSocket/SSE routes are parsed from that file but no emitter produces output from them.
//!
//! # Usage
//!
//! Wire `HttpExtension` into the alef pipeline via the `spikard-alef` bin crate:
//!
//! ```rust,no_run
//! fn main() -> std::process::ExitCode {
//!     alef::run_with_extensions(vec![
//!         Box::new(spikard_alef_ext::HttpExtension::new()),
//!     ])
//! }
//! ```

pub mod config;
pub mod emit;
pub mod ir;

use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use alef::core::template_env::TemplateEnv;
use alef::{Extension, ExtensionConfig};
use anyhow::{Result, anyhow};
use config::HttpExtensionConfig;

/// Alef extension that adds spikard's HTTP-domain IR to the generation pipeline.
///
/// Reads `spikard-http.toml` from the working directory and emits the ergonomic `App`
/// layers and the error classes.
pub struct HttpExtension {
    /// Load result cached on first access. A failed load is kept so that generation reports it.
    config: std::sync::OnceLock<Result<HttpExtensionConfig>>,
}

impl HttpExtension {
    /// Construct a new `HttpExtension`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            config: std::sync::OnceLock::new(),
        }
    }

    fn loaded_config(&self) -> Result<&HttpExtensionConfig> {
        self.config
            .get_or_init(HttpExtensionConfig::load_from_alef_toml)
            .as_ref()
            .map_err(|error| anyhow!("{error:#}"))
    }
}

impl Default for HttpExtension {
    fn default() -> Self {
        Self::new()
    }
}

impl Extension for HttpExtension {
    fn name(&self) -> &'static str {
        "spikard-http"
    }

    /// Parse is a no-op here — config is loaded lazily from disk in [`augment_surface`]
    /// and [`emit_for_language`]. The alef pipeline currently passes `None` for
    /// per-extension TOML sections; we read `alef.toml` directly instead.
    ///
    /// # Errors
    ///
    /// Never fails; always returns `Ok(ExtensionConfig::empty())`.
    fn parse_config(&self, _raw: Option<&toml::Value>) -> Result<ExtensionConfig> {
        Ok(ExtensionConfig::empty())
    }

    /// Hide the consuming service entrypoints from the C ABI and the bindings on top of it; see
    /// [`emit::ffi::hide_consuming_entrypoints`]. Give each error variant its code in the C ABI; see
    /// [`emit::ffi::assign_error_codes`].
    ///
    /// The HTTP IR from `alef.toml` is self-contained in the extension config. It is not reflected
    /// back into `ApiSurface` fields; [`emit_for_language`] emits from it directly.
    ///
    /// # Errors
    ///
    /// Returns an error if `spikard-http.toml` cannot be read or parsed, or if a listed error variant
    /// does not exist.
    fn augment_surface(&self, api: &mut ApiSurface, _cfg: &ExtensionConfig) -> Result<()> {
        self.loaded_config()?;
        emit::ffi::hide_consuming_entrypoints(api);
        emit::ffi::assign_error_codes(api)
    }

    /// Emit extra files for the given language using the HTTP IR from `alef.toml`.
    ///
    /// # Errors
    ///
    /// Returns an error if `spikard-http.toml` cannot be read or parsed, or if the per-language
    /// emitter fails to render templates.
    fn emit_for_language(
        &self,
        api: &ApiSurface,
        _cfg: &ExtensionConfig,
        language: Language,
        _env: &TemplateEnv,
    ) -> Result<Vec<GeneratedFile>> {
        let cfg = self.loaded_config()?;
        emit::emit_for_language(api, cfg, language)
    }

    /// Rewrite scaffold-pass entry files so the ergonomic surface is reachable
    /// through the package's real resolution path.
    ///
    /// For Node this points `package.json` at the emitted entry files. It is a scaffold
    /// file, which `transform_emitted_files` cannot reach because it only sees the
    /// bindings pass. See [`emit::napi::wire_ergonomic_entry`].
    ///
    /// For Java, build the package without preview features; see [`emit::java::drop_preview_features`].
    ///
    /// For C#, the `.editorconfig` gets the naming rule of the package.
    ///
    /// For Ruby, PHP, Elixir and Dart, copy the release profile into the manifest of the native crate; see
    /// [`emit::profile`].
    ///
    /// # Errors
    ///
    /// Returns an error if the scaffolded gemspec, Node entry files, `composer.json`, Elixir `mix.exs`, Java
    /// `pom.xml`, the manifest of the C ABI crate or that of a Tier 3 package has a form the rewrite does not
    /// recognize.
    fn transform_scaffold_files(
        &self,
        _api: &ApiSurface,
        _cfg: &ExtensionConfig,
        language: Language,
        files: &mut Vec<GeneratedFile>,
        _env: &TemplateEnv,
    ) -> Result<()> {
        match language {
            Language::Node => emit::napi::wire_ergonomic_entry(files)?,
            Language::Ruby => {
                emit::magnus::rewrite_gemspec(files)?;
                emit::magnus::wire_steep_libraries(files);
            }
            Language::Ffi => emit::ffi::use_workspace_lints(files)?,
            Language::Java => emit::java::drop_preview_features(files)?,
            Language::Kotlin => emit::kotlin::drop_sample(files),
            Language::Php => emit::php::wire_composer_manifests(files)?,
            Language::Csharp => emit::csharp::add_naming_rule(files),
            Language::Elixir => {
                emit::rustler::wire_nif_source_lint_scope(files);
                emit::rustler::rewrite_mix_project(files)?;
            }
            Language::Wasm | Language::Dart | Language::Swift | Language::Zig => {
                emit::tier::state_in_scaffold(files, language)?;
            }
            _ => {}
        }
        emit::profile::copy_release_profile(files, language)
    }

    /// For Kotlin, drop the bindings alef generates: the package is a hand-written extension of the Java
    /// artifact, see [`emit::kotlin`].
    ///
    /// For Kotlin Android, make the value-method mappers write bytes the way Rust reads them; see
    /// [`emit::kotlin::share_value_method_mapper`], and default the flattened map to empty; see
    /// [`emit::kotlin::default_flattened_map`]. Also state its tier in the POM; see [`emit::tier`].
    ///
    /// For Go, add the standard alef header to this extension's `app.go`, so that golangci-lint skips
    /// it as a generated file; see [`emit::go::add_generated_headers`].
    ///
    /// Also removes the `FromHandle` decoders alef emits in `binding.go` for types the Go
    /// binding excludes; see [`emit::go::drop_orphaned_handle_decoders`]. Makes `lastError` return the
    /// type of the core error; see [`emit::go_errors`].
    ///
    /// Also points the Go native-library installer and link flags at the archives a release publishes;
    /// see [`emit::go_native::use_release_archives`].
    ///
    /// For Node, compile the service glue from a file this extension can rewrite; see
    /// [`emit::service_api`]. For Python, Ruby and Elixir, compile the service glue of this extension
    /// instead of alef's; see [`emit::pyo3::transform`], [`emit::magnus::transform`] and
    /// [`emit::rustler::transform`].
    ///
    /// For PHP, repair the `config.m4` guard so a PIE source build runs cargo, and add the server
    /// functions `App.php` calls; see [`emit::php::transform`]. Convert the JWT secret at the core
    /// boundary; see [`emit::php::convert_jwt_secret`].
    ///
    /// For Elixir, add the server NIFs that `Spikard.Server` uses; see [`emit::rustler::transform`].
    ///
    /// For Node, PHP, Ruby and Elixir, replace the panics in the Rust sources; see [`emit::panics`].
    ///
    /// For the C ABI, compile this extension's service glue, drop unused declarations and add the function
    /// that creates a string; see [`emit::ffi::transform`] and [`emit::ffi_string`].
    ///
    /// For the C ABI and the bindings that load it, add the ABI version and the check of it; see
    /// [`emit::abi`].
    ///
    /// For Java, let the configuration builder take the port as an `int`; see
    /// [`emit::java::accept_int_port`]. Hide the FFI class behind `Spikard`; see
    /// [`emit::java_ffi::hide_ffi_class`]. Copy JSON arguments of `RouteBuilder` into native memory; see
    /// [`emit::java_json::accept_json_values`].
    ///
    /// For JNI, reject an export that takes a native handle or lets a panic through; see
    /// [`emit::jni::check_exports`]. Turn on the lints for unsafe code; see [`emit::jni::check_unsafe_code`].
    ///
    /// For JNI, Node, Python, PHP, Ruby, Elixir and Swift, document the unsafe code and deny undocumented
    /// unsafe code; see [`emit::safety`].
    ///
    /// For C#, run the code style analyzers in a build; see [`emit::csharp::enforce_code_style`].
    ///
    /// For Go and C#, drop the constructors whose C symbol is a field getter, and for C# pass `Copy`
    /// structs as handles; see [`emit::c_abi_calls`].
    ///
    /// For Ruby, Elixir, Swift and WebAssembly, keep the change of a method that changes its object, and
    /// fail on one that still drops it; see [`emit::mutators`].
    ///
    /// For Zig, export the `App` of this extension from the module root; see [`emit::zig`].
    ///
    /// For Dart, export the typed `App` and repair its bridge; see [`emit::dart`].
    ///
    /// For Swift, add an `App` whose server configuration takes effect, and fit the handler bridge to the
    /// `Handler` trait; see [`emit::swift`].
    ///
    /// # Errors
    ///
    /// Returns an error if alef output has a form a rewrite does not recognize, or if
    /// `spikard-http.toml` cannot be read or parsed for Go.
    fn transform_emitted_files(
        &self,
        api: &ApiSurface,
        _cfg: &ExtensionConfig,
        language: Language,
        files: &mut Vec<GeneratedFile>,
        _env: &TemplateEnv,
    ) -> Result<()> {
        emit::abi::transform(language, files)?;
        match language {
            Language::Ffi => {
                emit::ffi::transform(api, files)?;
                emit::ffi_string::export_alloc_string(files)?;
            }
            Language::Wasm => emit::wasm::name_reachable_crates(files)?,
            Language::Java => {
                emit::java::accept_int_port(files)?;
                emit::java_ffi::hide_ffi_class(files)?;
                emit::java_json::accept_json_values(files)?;
            }
            Language::Kotlin => emit::kotlin::drop_generated_bindings(files),
            Language::KotlinAndroid => {
                emit::kotlin::share_value_method_mapper(files)?;
                emit::kotlin::default_flattened_map(files)?;
                emit::tier::state_in_android_build(files)?;
            }
            Language::Go => {
                emit::go::add_generated_headers(files);
                emit::go::drop_orphaned_handle_decoders(files);
                emit::go_native::use_release_archives(files, self.loaded_config()?)?;
                emit::go_errors::transform(api, files)?;
                emit::c_abi_calls::drop_shadowed_go_constructors(api, files)?;
            }
            Language::Csharp => {
                emit::csharp::enforce_code_style(files)?;
                emit::c_abi_calls::drop_shadowed_csharp_constructors(api, files)?;
                emit::c_abi_calls::pass_copy_structs_as_handles(api, files);
            }
            Language::Python => emit::pyo3::transform(api, files)?,
            Language::Node => {
                emit::service_api::take_over(api, Language::Node, files)?;
                emit::napi::add_stream_glue(api, files);
                emit::panics::remove_from_node(files)?;
            }
            Language::Ruby => {
                emit::magnus::transform(api, files)?;
                emit::magnus::default_jwt_key_source(files)?;
                emit::panics::remove_from_ruby(files)?;
            }
            Language::Php => {
                emit::php::transform(files)?;
                emit::php::convert_jwt_secret(files)?;
                emit::panics::remove_from_php(files)?;
            }
            Language::Elixir => {
                emit::rustler::transform(api, files)?;
                emit::rustler::name_map_keys(files);
                emit::panics::remove_from_elixir(files)?;
            }
            Language::Jni => {
                emit::jni::remove_unreachable_destructors(files)?;
                emit::jni::check_exports(files)?;
                emit::jni::check_unsafe_code(files)?;
            }
            Language::Zig => emit::zig::transform(files)?,
            Language::Swift => emit::swift::transform(api, files)?,
            // alef writes the Dart crate in this pass, and the other native crates in the scaffold pass. ~keep
            Language::Dart => {
                emit::dart::transform(api, files)?;
                emit::profile::copy_release_profile(files, language)?;
            }
            _ => {}
        }
        emit::mutators::transform(api, language, files)?;
        emit::safety::document(language, files)
    }

    /// Contribute the ergonomic public-API re-exports to language-specific initialization files.
    ///
    /// For Python: Appends lines to `packages/python/spikard/__init__.py` with exact-line
    /// de-duplication. The appended content does not feed the generation-inputs hash,
    /// so `alef verify` remains fast. They add the parameter markers and take the native `Method`
    /// out of the package root: a route names its method with a string.
    ///
    /// For Node (TypeScript): Appends re-export lines to the generated index file so
    /// `import { App } from '@spikard/node'` resolves to the ergonomic App (not the
    /// low-level service App).
    ///
    /// # Errors
    ///
    /// Never fails; always returns `Ok(...)`.
    fn public_api_additions(
        &self,
        _api: &ApiSurface,
        _cfg: &ExtensionConfig,
        language: Language,
    ) -> Result<Vec<String>> {
        match language {
            Language::Python => Ok(PYTHON_INIT_ADDITIONS.iter().map(|line| (*line).to_owned()).collect()),
            Language::Node => Ok(NODE_INIT_ADDITIONS.iter().map(|line| (*line).to_owned()).collect()),
            Language::Ruby => Ok(RUBY_INIT_ADDITIONS.iter().map(|line| (*line).to_owned()).collect()),
            _ => Ok(Vec::new()),
        }
    }
}

/// Raw lines appended to `packages/python/spikard/__init__.py` to expose the ergonomic surface.
///
/// The `from .service import App` the backend emits already gives the `App` of `app.py`, because
/// `service.py` only re-exports it. The last lines change the backend-generated `__all__`, which lists
/// `App` and the native enum `Method`; nothing in the package root takes a `Method`.
const PYTHON_INIT_ADDITIONS: &[&str] = &[
    // `# noqa: F811`: the backend already imports the same class from `service.py`.
    "from .app import App  # noqa: F811",
    "from .params import Body, Cookie, Header, Path, Query",
    "from ._internal.converters import register_decoder",
    // Also replaces the `TestClient` of the extension module, which nothing can construct. ~keep
    "from .streams import SseContext, SseEvent, TestClient, WebSocket, WebSocketDisconnect  # noqa: F811",
    "__all__ += [\"SseContext\", \"SseEvent\", \"WebSocket\", \"WebSocketDisconnect\"]",
    "from .problem_codes import ProblemCode",
    "__all__ += [\"Body\", \"Cookie\", \"Header\", \"Path\", \"ProblemCode\", \"Query\", \"register_decoder\"]",
    "__all__.remove(\"Method\")",
    "del Method",
];

/// Raw lines appended to `packages/node/@spikard/node/index.ts` to expose the ergonomic surface.
///
/// Ordering matters: `export * from './app'` comes after any low-level App re-exports from the
/// backend so it shadows them, making `import { App } from '@spikard/node'` resolve to the
/// ergonomic App (which provides typed route registration with zod schema validation).
const NODE_INIT_ADDITIONS: &[&str] = &["export * from './app';"];

/// Raw lines appended to `packages/ruby/lib/spikard.rb` to expose the ergonomic surface.
///
/// Ordering matters: `require_relative 'spikard/app'` comes after the backend's low-level
/// imports so the ergonomic App class shadows the low-level one, making `require 'spikard'`
/// and `Spikard::App.new` resolve to the ergonomic typed-handler App.
const RUBY_INIT_ADDITIONS: &[&str] = &[
    "require_relative 'spikard/app'",
    "require_relative 'spikard/params'",
    "require_relative 'spikard/introspection'",
    "require_relative 'spikard/problem_codes'",
    "require_relative 'spikard/response'",
];

#[cfg(test)]
mod tests {
    use super::{HttpExtension, HttpExtensionConfig, NODE_INIT_ADDITIONS, PYTHON_INIT_ADDITIONS, RUBY_INIT_ADDITIONS};
    use alef::Extension;
    use alef::core::config::Language;
    use alef::core::ir::ApiSurface;
    use alef::core::template_env::TemplateEnv;
    use std::sync::OnceLock;

    #[test]
    fn a_misspelled_config_key_fails_generation_and_is_named() {
        let ext = HttpExtension {
            config: OnceLock::from(HttpExtensionConfig::parse(
                "[go_native]\nasset_names = \"spikard-{version}-{platform}.tar.gz\"\ntargets = []\n",
            )),
        };
        let mut api = ApiSurface::default();
        let cfg = ext.parse_config(None).unwrap();
        let env = TemplateEnv::new();

        let errors = [
            ext.augment_surface(&mut api, &cfg).expect_err("augment_surface"),
            ext.emit_for_language(&api, &cfg, Language::Go, &env)
                .expect_err("emit Go"),
            ext.emit_for_language(&api, &cfg, Language::Ruby, &env)
                .expect_err("emit Ruby"),
            ext.transform_emitted_files(&api, &cfg, Language::Go, &mut Vec::new(), &env)
                .expect_err("transform Go"),
        ];

        for error in errors {
            let message = error.to_string();
            assert!(message.contains("failed to parse spikard-http.toml"), "{message}");
            assert!(message.contains("asset_names"), "{message}");
        }
    }

    #[test]
    fn python_additions_expose_ergonomic_surface() {
        let ext = HttpExtension::new();
        let api = ApiSurface::default();
        let cfg = ext.parse_config(None).unwrap();
        let lines = ext.public_api_additions(&api, &cfg, Language::Python).unwrap();

        assert_eq!(
            lines, PYTHON_INIT_ADDITIONS,
            "python additions must match the canonical set"
        );
        assert!(lines.iter().any(|l| l == "from .app import App  # noqa: F811"));
        assert!(
            lines
                .iter()
                .any(|l| l == "from .params import Body, Cookie, Header, Path, Query")
        );
        assert!(
            lines
                .iter()
                .any(|l| l == "from ._internal.converters import register_decoder")
        );
        assert!(lines.iter().any(|l| l == "from .problem_codes import ProblemCode"));
        assert!(lines.iter().any(|l| l.starts_with("__all__ += [")));
        assert!(lines.ends_with(&["__all__.remove(\"Method\")".to_owned(), "del Method".to_owned()]));
    }

    #[test]
    fn node_additions_expose_ergonomic_surface() {
        let ext = HttpExtension::new();
        let api = ApiSurface::default();
        let cfg = ext.parse_config(None).unwrap();
        let lines = ext.public_api_additions(&api, &cfg, Language::Node).unwrap();

        assert_eq!(
            lines, NODE_INIT_ADDITIONS,
            "node additions must match the canonical set"
        );
        assert!(lines.iter().any(|l| l == "export * from './app';"));
    }

    #[test]
    fn ruby_additions_expose_ergonomic_surface() {
        let ext = HttpExtension::new();
        let api = ApiSurface::default();
        let cfg = ext.parse_config(None).unwrap();
        let lines = ext.public_api_additions(&api, &cfg, Language::Ruby).unwrap();

        assert_eq!(
            lines, RUBY_INIT_ADDITIONS,
            "ruby additions must match the canonical set"
        );
        assert!(lines.iter().any(|l| l == "require_relative 'spikard/app'"));
        assert!(lines.iter().any(|l| l == "require_relative 'spikard/params'"));
        assert!(lines.iter().any(|l| l == "require_relative 'spikard/introspection'"));
        assert!(lines.iter().any(|l| l == "require_relative 'spikard/problem_codes'"));
        assert!(lines.iter().any(|l| l == "require_relative 'spikard/response'"));
    }

    #[test]
    fn other_languages_additions_are_empty() {
        let ext = HttpExtension::new();
        let api = ApiSurface::default();
        let cfg = ext.parse_config(None).unwrap();
        for lang in [Language::Go, Language::Rust] {
            assert!(
                ext.public_api_additions(&api, &cfg, lang).unwrap().is_empty(),
                "{lang:?} must contribute no init additions",
            );
        }
    }

    /// The ergonomic `App` layers are the API users actually call, and they are emitted from the
    /// static templates rather than hand-written in `packages/`. Editing the emitted file instead
    /// of the template is silently undone by the next regen, so assert the per-route middleware
    /// surface is present in the template *source* — this fails at `cargo test` time rather than
    /// after a regeneration nobody re-reads. ~keep
    #[test]
    fn every_ergonomic_app_template_exposes_the_per_route_middleware_surface() {
        const TEMPLATES: &[(&str, &str, &[&str])] = &[
            (
                "pyo3/app.py",
                include_str!("templates/pyo3/app.py.jinja"),
                &["authorization", "lifecycle_hooks", "openrpc_spec", "RouteMiddleware"],
            ),
            (
                "magnus/app.rb",
                include_str!("templates/magnus/app.rb.jinja"),
                &[
                    "authorization",
                    "lifecycle_hooks",
                    "openrpc_spec",
                    "ROUTE_MIDDLEWARE_KEYS",
                ],
            ),
            (
                "go/app.go",
                include_str!("templates/go/app.go.jinja"),
                &[
                    "WithAuthorization",
                    "WithLifecycleHooks",
                    "WithOpenrpcSpec",
                    "RouteOption",
                ],
            ),
            (
                "napi/app.cjs",
                include_str!("templates/napi/app.cjs.jinja"),
                &["authorization", "lifecycleHooks", "openrpcSpec", "MIDDLEWARE_OPTIONS"],
            ),
            (
                "napi/app.d.ts",
                include_str!("templates/napi/app.d.ts.jinja"),
                &["authorization", "lifecycleHooks", "openrpcSpec", "RouteMiddleware"],
            ),
            (
                "php/app.php",
                include_str!("templates/php/app.php.jinja"),
                &[
                    "authorization",
                    "lifecycleHooks",
                    "openrpcSpec",
                    "applyRouteOptions",
                    "registerRoute",
                ],
            ),
        ];

        for (name, source, required) in TEMPLATES {
            for needle in *required {
                assert!(
                    source.contains(needle),
                    "{name} template must expose `{needle}`; per-route middleware was likely added \
                     to the generated output in packages/ instead of to this template",
                );
            }
        }
    }
}
