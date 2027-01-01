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
use anyhow::{Context as _, Result};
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

/// The head of the `config.m4` body as alef renders it.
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

/// The cargo build and the search for its library as alef renders them.
///
/// The whole of `crates/spikard-php/src/lib.rs` is gated on the `extension-module` feature, which is not a default
/// feature. Without it cargo builds a library that has no `get_module` symbol, and PHP cannot load it. The search
/// looks in the default target directory only, so it fails when `CARGO_TARGET_DIR` is set.
const CONFIG_M4_STOCK_BUILD: &str = r#"      (cd crates/spikard-php && cargo build --release) || exit 1

      dnl Detect output filename based on platform
      if test -f "crates/spikard-php/target/release/libspikard_php.dylib"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.dylib"
      elif test -f "crates/spikard-php/target/release/libspikard_php.so"; then
        cargo_lib="crates/spikard-php/target/release/libspikard_php.so"
      else
        echo "ERROR: cargo build succeeded but .so/.dylib not found in crates/spikard-php/target/release" >&2
        exit 1
      fi
"#;

/// The working replacement for [`CONFIG_M4_STOCK_BUILD`].
const CONFIG_M4_FIXED_BUILD: &str = r#"      dnl The crate is excluded from the root workspace, so its default target directory is its own.
      dnl --target-dir also overrides a configured build.target-dir. A relative path is relative to the crate.
      target_dir="${CARGO_TARGET_DIR:-target}"
      (cd crates/spikard-php && cargo build --release --features extension-module --target-dir "$target_dir") || exit 1
      case "$target_dir" in
        /*) release_dir="$target_dir/release" ;;
        *) release_dir="crates/spikard-php/$target_dir/release" ;;
      esac

      dnl Detect output filename based on platform
      if test -f "$release_dir/libspikard_php.dylib"; then
        cargo_lib="$release_dir/libspikard_php.dylib"
      elif test -f "$release_dir/libspikard_php.so"; then
        cargo_lib="$release_dir/libspikard_php.so"
      else
        echo "ERROR: cargo build succeeded but .so/.dylib not found in $release_dir" >&2
        exit 1
      fi
"#;

/// The root manifest, which PIE and Packagist read.
const ROOT_MANIFEST: &str = "composer.json";

/// The manifest of the Composer library that holds `App`.
const PACKAGE_MANIFEST: &str = "packages/php/composer.json";

/// The PSR-4 entry of the root manifest as alef renders it. The target holds the Rust sources
/// and class stubs that only throw, so nothing may autoload from it.
const STOCK_AUTOLOAD: &str = r#""Spikard\\Php\\": "crates/spikard-php/src/""#;

/// The replacement for [`STOCK_AUTOLOAD`]. The extension defines every `Spikard\Php` class.
const FIXED_AUTOLOAD: &str = r#""Spikard\\": "packages/php/src/""#;

/// Point the root `composer.json` at `App.php` and add the manifest of the PHP library.
///
/// Composer never installs a package of type `php-ext`, which PIE requires of the root manifest, so
/// `App` needs a manifest of type `library`. Its metadata comes from the root manifest.
///
/// # Errors
///
/// Returns an error if the root manifest is missing or has another form than alef gives it.
pub fn wire_composer_manifests(files: &mut Vec<GeneratedFile>) -> Result<()> {
    let root = Path::new(ROOT_MANIFEST);
    replace_exactly(files, root, STOCK_AUTOLOAD, FIXED_AUTOLOAD, 1)?;
    let manifest = files
        .iter()
        .find(|file| file.path == root)
        .map_or_default(|file| file.content.as_str());

    let mut content = include_str!("../templates/php/composer.json.jinja").to_owned();
    for (placeholder, key) in [
        ("{{ description }}", "description"),
        ("{{ php }}", "php"),
        ("{{ phpunit }}", "phpunit/phpunit"),
        ("{{ keywords }}", "keywords"),
    ] {
        content = content.replace(placeholder, manifest_value(manifest, key)?);
    }
    files.push(GeneratedFile {
        path: PathBuf::from(PACKAGE_MANIFEST),
        content,
        generated_header: false,
    });
    Ok(())
}

/// The JSON text of `key`, which alef writes on one line.
fn manifest_value<'a>(manifest: &'a str, key: &str) -> Result<&'a str> {
    let prefix = format!("\"{key}\": ");
    manifest
        .lines()
        .find_map(|line| line.trim_start().strip_prefix(&prefix))
        .map(|value| value.trim_end().trim_end_matches(','))
        .with_context(|| format!("{ROOT_MANIFEST}: no `{key}`; check whether an alef template changed"))
}

/// Repair the `config.m4` alef renders so a PIE source build runs cargo, then finds and keeps its library.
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
/// Returns an error if `lib.rs` does not build its module entry as alef does.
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

/// Where alef moves the JWT secret between the core type and the PHP class, each with its replacement.
///
/// The core field is a `SecretString`, and the PHP class holds a `String`.
const JWT_SECRET_CONVERSIONS: [(&str, &str); 3] = [
    (
        "spikard::JwtKeySource::Secret { secret }.into()",
        "spikard::JwtKeySource::Secret { secret: secret.into() }.into()",
    ),
    ("secret: Some(secret)", "secret: Some(secret.into_plain())"),
    (
        "secret: val.secret.unwrap_or_default()",
        "secret: val.secret.unwrap_or_default().into()",
    ),
];

/// Convert the JWT secret between `String` and `SecretString` in `lib.rs`.
///
/// alef converts a transparent string in the fields of an enum variant for its other bindings, but not
/// in the factory and the two conversions of a PHP class for a tagged enum.
///
/// # Errors
///
/// Returns an error if `lib.rs` no longer moves the secret in that form.
pub fn convert_jwt_secret(files: &mut [GeneratedFile]) -> Result<()> {
    for (stock, converted) in JWT_SECRET_CONVERSIONS {
        replace_exactly(files, Path::new(LIB_RS), stock, converted, 1)?;
    }
    Ok(())
}

/// Emit PHP HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(_api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let files = vec![GeneratedFile {
        path: PathBuf::from("packages/php/src/App.php"),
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
    use super::{
        CONFIG_M4_FIXED_BUILD, PACKAGE_MANIFEST, ROOT_MANIFEST, convert_jwt_secret, emit, transform,
        wire_composer_manifests, wire_config_m4,
    };
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;
    use std::path::{Path, PathBuf};

    /// `config.m4` as alef renders it for this repository.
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

    /// `composer.json` as alef renders it for this repository, without the parts not read here.
    const STOCK_MANIFEST: &str = r#"{
  "name": "goldziher/spikard",
  "description": "Codegen-first polyglot web toolkit with a Rust core and bindings for 14 languages",
  "license": "MIT",
  "type": "php-ext",
  "require": {
    "php": ">=8.3"
  },
  "require-dev": {
    "phpunit/phpunit": "^11.5 || ^12.0 || ^13.1"
  },
  "autoload": {
    "psr-4": {
      "Spikard\\Php\\": "crates/spikard-php/src/"
    }
  },
  "keywords": ["framework", "http", "polyglot", "rust", "web"],
  "extra": {}
}
"#;

    const COMMITTED_ROOT_MANIFEST: &str = include_str!("../../../../composer.json");
    const COMMITTED_PACKAGE_MANIFEST: &str = include_str!("../../../../packages/php/composer.json");

    fn manifests(root: &str) -> anyhow::Result<Vec<GeneratedFile>> {
        let mut files = vec![GeneratedFile {
            path: PathBuf::from(ROOT_MANIFEST),
            content: root.to_owned(),
            generated_header: false,
        }];
        wire_composer_manifests(&mut files).map(|()| files)
    }

    /// The formatter breaks lists over several lines, so compare without white space.
    fn compact(json: &str) -> String {
        json.split_whitespace().collect()
    }

    #[test]
    fn both_composer_manifests_autoload_the_directory_of_app_php() {
        let files = manifests(STOCK_MANIFEST).unwrap();
        let app = &emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap()[0];

        assert_eq!(app.path, Path::new("packages/php/src/App.php"));
        assert!(app.content.contains("\nnamespace Spikard;\n"));
        assert!(files[0].content.contains(r#""Spikard\\": "packages/php/src/""#));
        assert_eq!(files[1].path, Path::new(PACKAGE_MANIFEST));
        assert!(files[1].content.contains(r#""Spikard\\": "src/""#));
        for file in &files {
            assert!(
                !file.content.contains("crates/spikard-php/src"),
                "{}",
                file.path.display()
            );
        }
    }

    #[test]
    fn the_package_manifest_is_a_library_with_the_metadata_of_the_root_manifest() {
        let files = manifests(STOCK_MANIFEST).unwrap();

        assert!(files[1].content.contains(r#""type": "library""#));
        assert_eq!(compact(&files[1].content), compact(COMMITTED_PACKAGE_MANIFEST));
    }

    #[test]
    fn the_committed_root_manifest_has_the_rewritten_autoload_entry() {
        assert!(COMMITTED_ROOT_MANIFEST.contains(r#""Spikard\\": "packages/php/src/""#));
        assert!(!COMMITTED_ROOT_MANIFEST.contains("crates/spikard-php/src"));
    }

    #[test]
    fn a_root_manifest_in_another_form_is_an_error() {
        let moved = STOCK_MANIFEST.replace("crates/spikard-php/src/", "src/");
        assert!(manifests(&moved).is_err());

        let undescribed = STOCK_MANIFEST.replace("\"description\"", "\"summary\"");
        assert_eq!(
            manifests(&undescribed).unwrap_err().to_string(),
            "composer.json: no `description`; check whether an alef template changed"
        );
    }

    #[test]
    fn config_m4_builds_the_feature_the_extension_is_gated_on() {
        let manifest = include_str!("../../../spikard-php/Cargo.toml");
        let library = include_str!("../../../spikard-php/src/lib.rs");
        assert!(manifest.contains("\nextension-module = []\n"));
        assert!(library.contains("#![cfg(feature = \"extension-module\")]"));
        assert_eq!(COMMITTED_CONFIG_M4.matches(CONFIG_M4_FIXED_BUILD).count(), 1);
    }

    #[test]
    fn config_m4_takes_the_library_from_the_directory_cargo_builds_in() {
        let workspace = include_str!("../../../../Cargo.toml");
        let (_, excluded) = workspace.split_once("\nexclude = [").unwrap();
        assert!(excluded.split_once(']').unwrap().0.contains("\"crates/spikard-php\""));

        let wired = wire("config.m4", STOCK_CONFIG_M4);
        for line in [
            r#"target_dir="${CARGO_TARGET_DIR:-target}""#,
            r#"--target-dir "$target_dir")"#,
            r#"/*) release_dir="$target_dir/release" ;;"#,
            r#"*) release_dir="crates/spikard-php/$target_dir/release" ;;"#,
        ] {
            assert_eq!(wired.matches(line).count(), 1, "{line}");
        }
        assert!(!wired.contains("crates/spikard-php/target"));
    }

    #[test]
    fn other_files_are_left_unchanged() {
        assert_eq!(wire("other.m4", STOCK_CONFIG_M4), STOCK_CONFIG_M4);
    }

    /// The part of `get_module` this extension changes, shortened from what alef renders.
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

    /// Serializing the core configuration leaves the secrets out, so the service must add them back.
    #[test]
    fn the_configuration_json_keeps_the_auth_secrets() {
        let mut files = library(STOCK_LIB_RS);
        transform(&mut files).unwrap();
        let service = &files[1].content;

        let conversion = &service[service.find("fn server_config_json").unwrap()..];
        assert!(conversion.contains("insert_auth_secrets(&mut fields, &config)?;"));
        for insertion in ["\"key\".to_owned(), key", "\"keys\".to_owned(), Value::from(keys)"] {
            assert_eq!(service.matches(insertion).count(), 1, "{insertion}");
        }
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
    fn the_jwt_secret_is_converted_at_the_core_boundary() {
        let mut files = library(
            "spikard::JwtKeySource::Secret { secret }.into()\n\
             secret: Some(secret),\n\
             secret: val.secret.unwrap_or_default(),\n",
        );
        convert_jwt_secret(&mut files).unwrap();

        assert_eq!(
            files[0].content,
            "spikard::JwtKeySource::Secret { secret: secret.into() }.into()\n\
             secret: Some(secret.into_plain()),\n\
             secret: val.secret.unwrap_or_default().into(),\n"
        );
        assert!(convert_jwt_secret(&mut library("fn other() {}\n")).is_err());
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
            app.matches("$this->config === null ? null : \\app_config_json($this->config),")
                .count(),
            1
        );
    }
}
