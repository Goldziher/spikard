//! PHP (ext-php-rs) emission for HTTP extension.
//!
//! Emits the ergonomic `App.php` typed-handler layer and the Rust functions that run its server.
//! The remaining HTTP surface (lifecycle hooks, WebSocket/SSE routes, error types) is not yet
//! implemented for PHP and is logged at debug level.

use super::rewrite::replace_exactly;
use super::service_api::SERVICE_FILE;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// The library root of the extension crate.
const LIB_RS: &str = "crates/spikard-php/src/lib.rs";

/// Where alef turns the module builder into the module entry.
const MODULE_BUILD: &str = "        match builder.try_into() {\n";

/// The replacement for [`MODULE_BUILD`]. alef registers classes only, never functions.
const MODULE_BUILD_WITH_SERVICE: &str =
    "        let builder = service::register(builder);\n        match builder.try_into() {\n";

/// The declaration of the service module, which alef does not write for PHP.
const SERVICE_MODULE: &str = "\n#[path = \"service_configured.rs\"]\nmod service;\n";

/// The head of the `config.m4` body as alef 1.0.3 renders it.
///
/// `PHP_ARG_ENABLE` sets `PHP_SPIKARD_PHP`, never `PHP_SPIKARD_PHP_ENABLED`, so the block and the
/// cargo build in it are always skipped.
const CONFIG_M4_STOCK_HEAD: &str = r#"if test "$PHP_SPIKARD_PHP_ENABLED" = "yes"; then
  dnl Register the extension directory so phpize creates modules/ and sets up build rules.
  PHP_NEW_EXTENSION(spikard_php, [], $ext_shared)
"#;

/// The working replacement for [`CONFIG_M4_STOCK_HEAD`].
///
/// `PHP_NEW_EXTENSION` is dropped as well. With an empty source list its make rule links an empty
/// module into `modules/` after configure has put the cargo library there. `phpize` creates
/// `modules/` and installs its contents without it; `PHP_ADD_BUILD_DIR` is the one side effect
/// still needed, because `configure` passes the list to `mkdir -p`.
const CONFIG_M4_FIXED_HEAD: &str = r#"if test "$PHP_SPIKARD_PHP" != "no"; then
  dnl PHP_NEW_EXTENSION is left out on purpose: without C sources its link rule makes an empty
  dnl spikard_php.so and copies it over the cargo library in modules/.
  PHP_ADD_BUILD_DIR([.])
"#;

/// The cargo command as alef 1.0.3 renders it.
///
/// The whole of `crates/spikard-php/src/lib.rs` is gated on the `extension-module` feature, which is not a default
/// feature. Without it cargo builds a library that has no `get_module` symbol, and PHP cannot load it.
const CONFIG_M4_STOCK_BUILD: &str = "cargo build --release)";

/// The working replacement for [`CONFIG_M4_STOCK_BUILD`].
const CONFIG_M4_FIXED_BUILD: &str = "cargo build --release --features extension-module)";

/// Repair the `config.m4` alef renders so a PIE source build runs cargo and keeps its library.
///
/// The committed `config.m4` carries no alef marker, so alef never overwrites it. This rewrite
/// covers a file that is recreated; keep the two in step. Idempotent.
pub fn wire_config_m4(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        if file.path.file_name().and_then(|n| n.to_str()) != Some("config.m4") {
            continue;
        }
        for (stock, fixed) in [
            (CONFIG_M4_STOCK_HEAD, CONFIG_M4_FIXED_HEAD),
            (CONFIG_M4_STOCK_BUILD, CONFIG_M4_FIXED_BUILD),
        ] {
            if file.content.contains(stock) {
                file.content = file.content.replacen(stock, fixed, 1);
            } else if !file.content.contains(fixed) {
                tracing::warn!(
                    "config.m4 no longer matches the alef template this extension repairs; review wire_config_m4"
                );
            }
        }
    }
}

/// Rewrite the PHP bindings.
///
/// Repairs `config.m4` with [`wire_config_m4`], and adds the module that defines the server
/// functions to `lib.rs`.
///
/// # Errors
///
/// Returns an error if `lib.rs` does not build its module entry as alef 1.0.3 does.
pub fn transform(files: &mut Vec<GeneratedFile>) -> Result<()> {
    wire_config_m4(files);
    wire_service(files)
}

/// Add the module that defines `app_run`, `app_into_router` and `app_config_json`, and register it.
///
/// The `service.rs` alef writes is not used: it does not compile, because it names a `Bound` type
/// that `ext-php-rs` does not have, and no `lib.rs` declares it.
fn wire_service(files: &mut Vec<GeneratedFile>) -> Result<()> {
    let lib = Path::new(LIB_RS);
    replace_exactly(files, lib, MODULE_BUILD, MODULE_BUILD_WITH_SERVICE, 1)?;
    for file in files.iter_mut().filter(|file| file.path == lib) {
        file.content.push_str(SERVICE_MODULE);
    }
    files.push(GeneratedFile {
        path: lib.with_file_name(SERVICE_FILE),
        content: include_str!("../templates/php/service.rs.jinja").to_owned(),
        generated_header: true,
    });
    Ok(())
}

/// Emit PHP HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(_api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let files = vec![GeneratedFile {
        path: PathBuf::from("packages/php/spikard/App.php"),
        content: include_str!("../templates/php/app.php.jinja").to_owned(),
        generated_header: true,
    }];

    if !cfg.lifecycle_hooks.is_empty() {
        tracing::debug!(
            "lifecycle hook emission not implemented for php ({} hooks)",
            cfg.lifecycle_hooks.len()
        );
    }
    if !cfg.websocket_routes.is_empty() {
        tracing::debug!(
            "WebSocket route emission not implemented for php ({} routes)",
            cfg.websocket_routes.len()
        );
    }
    if !cfg.sse_routes.is_empty() {
        tracing::debug!(
            "SSE route emission not implemented for php ({} routes)",
            cfg.sse_routes.len()
        );
    }
    if !cfg.error_types.is_empty() {
        tracing::debug!(
            "error type emission not implemented for php ({} types)",
            cfg.error_types.len()
        );
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{emit, transform, wire_config_m4};
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;
    use std::path::{Path, PathBuf};

    /// `config.m4` as alef 1.0.3 renders it for this repository.
    const STOCK_CONFIG_M4: &str = r#"dnl Configuration for Rust-based PHP extension via ext-php-rs.
dnl Allows phpize to recognize this extension during source compilation (PIE fallback).

PHP_ARG_ENABLE([spikard_php],
  [whether to enable the spikard_php extension],
  [AS_HELP_STRING([--enable-spikard_php],
    [Enable spikard_php extension support])],
  [yes])

if test "$PHP_SPIKARD_PHP_ENABLED" = "yes"; then
  dnl Register the extension directory so phpize creates modules/ and sets up build rules.
  PHP_NEW_EXTENSION(spikard_php, [], $ext_shared)

  dnl Invoke cargo build to compile the Rust FFI library and copy it to modules/.
  AC_CONFIG_COMMANDS([cargo-build], [
    if test -f "crates/spikard-php/Cargo.toml"; then
      (cd crates/spikard-php && cargo build --release) || exit 1

      dnl Detect output filename based on platform
      if test -f "crates/spikard-php/target/release/libspikard_php.dylib"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.dylib"
      elif test -f "crates/spikard-php/target/release/libspikard_php.so"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.so"
      else
        echo "ERROR: cargo build succeeded but .so/.dylib not found in crates/spikard-php/target/release" >&2
        exit 1
      fi

      mkdir -p modules
      cp "$cargo_lib" "modules/spikard_php.so" || exit 1
    else
      echo "ERROR: crates/spikard-php/Cargo.toml not found" >&2
      exit 1
    fi
  ], [])
fi
"#;

    const COMMITTED_CONFIG_M4: &str = include_str!("../../../../config.m4");

    fn wire(path: &str, content: &str) -> String {
        let mut files = vec![GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }];
        wire_config_m4(&mut files);
        files.remove(0).content
    }

    #[test]
    fn stock_config_m4_is_rewritten_to_the_committed_file() {
        assert_eq!(wire("config.m4", STOCK_CONFIG_M4), COMMITTED_CONFIG_M4);
    }

    #[test]
    fn repaired_config_m4_is_left_unchanged() {
        assert_eq!(wire("config.m4", COMMITTED_CONFIG_M4), COMMITTED_CONFIG_M4);
    }

    #[test]
    fn config_m4_builds_the_feature_the_extension_is_gated_on() {
        let manifest = include_str!("../../../spikard-php/Cargo.toml");
        let library = include_str!("../../../spikard-php/src/lib.rs");
        assert!(manifest.contains("\nextension-module = []\n"));
        assert!(library.contains("#![cfg(feature = \"extension-module\")]"));
        assert!(COMMITTED_CONFIG_M4.contains("cargo build --release --features extension-module)"));
    }

    #[test]
    fn other_files_are_left_unchanged() {
        assert_eq!(wire("other.m4", STOCK_CONFIG_M4), STOCK_CONFIG_M4);
    }

    /// The part of `get_module` this extension changes, shortened from what alef 1.0.3 renders.
    const STOCK_LIB_RS: &str = r"        let builder = builder
            .class::<RouteBuilder>()
        ;
        match builder.try_into() {
            Ok((entry, startup, owned)) => (entry, owned),
        }
";

    fn library(content: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: PathBuf::from("crates/spikard-php/src/").join("lib.rs"),
            content: content.to_owned(),
            generated_header: false,
        }]
    }

    #[test]
    fn the_library_compiles_and_registers_the_service_module() {
        let mut files = library(STOCK_LIB_RS);
        transform(&mut files).unwrap();

        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0].content,
            r#"        let builder = builder
            .class::<RouteBuilder>()
        ;
        let builder = service::register(builder);
        match builder.try_into() {
            Ok((entry, startup, owned)) => (entry, owned),
        }

#[path = "service_configured.rs"]
mod service;
"#
        );
        assert_eq!(files[1].path, Path::new("crates/spikard-php/src/service_configured.rs"));
        assert!(files[1].generated_header);
    }

    #[test]
    fn every_function_app_php_calls_takes_the_configuration_and_is_registered() {
        let mut files = library(STOCK_LIB_RS);
        transform(&mut files).unwrap();
        let service = &files[1].content;

        for signature in [
            "pub fn app_run(registrations: &ZendHashTable, config_json: Option<String>)",
            "pub fn app_into_router(registrations: &ZendHashTable, config_json: Option<String>)",
            "pub fn app_config_json(config: &ServerConfig)",
        ] {
            assert_eq!(service.matches(signature).count(), 1, "{signature}");
        }
        for name in ["app_run", "app_into_router", "app_config_json"] {
            assert_eq!(
                service.matches(&format!(".function(wrap_function!({name}))")).count(),
                1,
                "{name} must be registered"
            );
        }
        assert_eq!(
            service.matches("spikard::App::new().config(config)").count(),
            1,
            "both entry points must build the app with the configuration"
        );
    }

    #[test]
    fn a_library_without_the_module_builder_is_an_error() {
        let mut files = library("fn other() {}\n");
        let error = transform(&mut files).unwrap_err();

        assert!(
            error
                .to_string()
                .starts_with("crates/spikard-php/src/lib.rs: expected 1 occurrences"),
            "{error}"
        );
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, "fn other() {}\n");
    }

    #[test]
    fn app_php_passes_its_configuration_to_the_server() {
        let files = emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap();
        assert_eq!(files.len(), 1);
        let app = &files[0].content;

        assert_eq!(
            app.matches("public function config(ServerConfig $config): self")
                .count(),
            1
        );
        assert_eq!(app.matches("app_run(").count(), 1);
        assert_eq!(
            app.matches("$this->config === null ? null : app_config_json($this->config),")
                .count(),
            1
        );
    }
}
