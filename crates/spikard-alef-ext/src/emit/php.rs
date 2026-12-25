//! PHP (ext-php-rs) emission for HTTP extension.
//!
//! Emits the ergonomic `App.php` typed-handler layer. The remaining HTTP
//! surface (lifecycle hooks, WebSocket/SSE routes, error types) is not yet
//! implemented for PHP and is logged at debug level.

use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::PathBuf;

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

/// Repair the `config.m4` alef renders so a PIE source build runs cargo and keeps its library.
///
/// The committed `config.m4` carries no alef marker, so alef never overwrites it. This rewrite
/// covers a file that is recreated; keep the two in step. Idempotent.
pub fn wire_config_m4(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        if file.path.file_name().and_then(|n| n.to_str()) != Some("config.m4") {
            continue;
        }
        if file.content.contains(CONFIG_M4_STOCK_HEAD) {
            file.content = file.content.replacen(CONFIG_M4_STOCK_HEAD, CONFIG_M4_FIXED_HEAD, 1);
        } else if !file.content.contains(CONFIG_M4_FIXED_HEAD) {
            tracing::warn!(
                "config.m4 no longer matches the alef template this extension repairs; review wire_config_m4"
            );
        }
    }
}

/// Rewrite the PHP bindings.
///
/// Repairs `config.m4` with [`wire_config_m4`]. The `lib.rs` in `files` does not declare a `service`
/// module, so the `service.rs` alef writes beside it is not compiled.
///
/// # Errors
///
/// Never fails; always returns `Ok(())`.
pub fn transform(files: &mut [GeneratedFile]) -> Result<()> {
    wire_config_m4(files);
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
    use super::wire_config_m4;
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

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
    fn other_files_are_left_unchanged() {
        assert_eq!(wire("other.m4", STOCK_CONFIG_M4), STOCK_CONFIG_M4);
    }
}
