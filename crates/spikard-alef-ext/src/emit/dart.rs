//! Dart (`flutter_rust_bridge`) emission for the HTTP extension: the `App` server API.
//!
//! The `App` that `flutter_rust_bridge` generates takes and returns JSON text, reports a failure as
//! an integer, and names a method `get_`. The package does not export it. `app.dart`, which this
//! module adds, wraps it with typed requests, responses and exceptions.
//!
//! The Rust half of the bridge needs a repair: it reported a rejected route as registered, and `run`
//! took a blocking lock on a tokio worker, which panics. alef writes that file in a stage that calls
//! no extension hook, so this module adds the corrected text under another name and points the
//! module declaration at it.

use super::rewrite::replace_exactly;
use super::service_api::render_file;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::{Path, PathBuf};

const APP_FILE: &str = "packages/dart/lib/src/app.dart";
const APP_SOURCE: &str = include_str!("../templates/dart/app.dart.jinja");

const BARREL: &str = "packages/dart/lib/spikard.dart";
const ALEF_EXPORT: &str = "export 'src/spikard.dart';\n";
const EXPORT: &str = "export 'src/app.dart';\nexport 'src/spikard.dart' hide Response, createResponseFromJson;\n";

const LIBRARY: &str = "packages/dart/rust/src/lib.rs";
const ALEF_MODULE: &str = "\nmod service_api;\n";
const MODULE: &str = "\n#[path = \"service_api_configured.rs\"]\nmod service_api;\n";

/// `RouteBuilder::sync` marks a handler of another language as synchronous. It has no meaning here,
/// and the bridge names it `sync_`, because `sync` is a word of the language.
const ALEF_SYNC: &str = "    #[frb]\n    pub fn sync(";
const SYNC: &str = "    #[frb(ignore)]\n    pub fn sync(";

/// `GraphQLRouteConfig::default` equals `new`, and the bridge names it `default_` for the same reason.
const ALEF_DEFAULT: &str = "    #[frb]\n    pub fn default(";
const DEFAULT: &str = "    #[frb(ignore)]\n    pub fn default(";

/// The file alef writes, which no crate compiles after [`transform`].
const ALEF_SERVICE_FILE: &str = "service_api.rs";
const SERVICE_FILE: &str = "service_api_configured.rs";

const ALEF_RUN_LOCK: &str =
    "        let mut guard = self.inner.blocking_lock();\n        let inner = guard.take().ok_or_else(";
const RUN_LOCK: &str = "        let mut guard = self.inner.lock().await;\n        let inner = guard.take().ok_or_else(";

const ALEF_DISCARD: &str = "            let _ = inner.route(";
const REGISTER: &str = "            let registered = inner.route(";
const ALEF_REGISTERED: &str = "\n            );\n            0\n        } else {";
const REGISTERED: &str = "\n            );\n            i32::from(registered.is_err())\n        } else {";

/// Emit `app.dart`.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(_api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    Ok(vec![GeneratedFile {
        path: PathBuf::from(APP_FILE),
        content: APP_SOURCE.to_owned(),
        generated_header: true,
    }])
}

/// Export `app.dart` and repair the Rust half of the bridge. Does nothing without services.
///
/// # Errors
///
/// Returns an error if alef renders no service glue, or if one of the files does not hold the text to
/// replace.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    let service = configured_service(render_file(api, Language::Dart, ALEF_SERVICE_FILE)?)?;
    rewire(files)?;
    files.push(service);
    Ok(())
}

fn rewire(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(files, Path::new(BARREL), ALEF_EXPORT, EXPORT, 1)?;
    replace_exactly(files, Path::new(LIBRARY), ALEF_SYNC, SYNC, 1)?;
    replace_exactly(files, Path::new(LIBRARY), ALEF_DEFAULT, DEFAULT, 1)?;
    replace_exactly(files, Path::new(LIBRARY), ALEF_MODULE, MODULE, 1)
}

fn configured_service(mut service: GeneratedFile) -> Result<GeneratedFile> {
    service.path.set_file_name(SERVICE_FILE);
    let path = service.path.clone();
    let mut files = [service];
    for (old, new) in [
        (ALEF_RUN_LOCK, RUN_LOCK),
        (ALEF_DISCARD, REGISTER),
        (ALEF_REGISTERED, REGISTERED),
    ] {
        replace_exactly(&mut files, &path, old, new, 1)?;
    }
    let [service] = files;
    Ok(service)
}

#[cfg(test)]
mod tests {
    use super::{ALEF_SERVICE_FILE, APP_SOURCE, BARREL, LIBRARY, configured_service, rewire};
    use crate::emit::service_api::{crate_config, render_named, surface_with_route};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const EXAMPLE: &str = include_str!("../../../../packages/dart/example/spikard_example.dart");
    const SNIPPET: &str = include_str!("../../../../docs/snippets/dart/hello_route.md");
    const PUBSPEC: &str = include_str!("../../../../packages/dart/pubspec.yaml");
    const INSTALLATION_TEMPLATE: &str = include_str!("../../../../templates/readme/partials/installation.md.jinja");

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    #[test]
    fn the_bridge_reports_a_rejected_route_and_runs_without_a_blocking_lock() {
        let api = surface_with_route();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let service =
            configured_service(render_named(&api, Language::Dart, &config, ALEF_SERVICE_FILE).unwrap()).unwrap();

        assert_eq!(
            service.path,
            Path::new("packages/dart/rust/src/service_api_configured.rs")
        );
        assert!(service.content.contains("i32::from(registered.is_err())"));
        let (_, run) = service.content.split_once("pub async fn run(").unwrap();
        assert!(run.contains("self.inner.lock().await"));
        assert!(!run.contains("blocking_lock"));
    }

    #[test]
    fn the_package_exports_the_typed_app() {
        let mut files = vec![
            file(BARREL, "export 'src/spikard.dart';\n"),
            file(
                LIBRARY,
                "    #[frb]\n    pub fn sync(self, ) -> RouteBuilder {\n    \
                 #[frb]\n    pub fn default() -> GraphQLRouteConfig {\n\
                 \nmod service_api;\npub use service_api::*;\n",
            ),
        ];
        rewire(&mut files).unwrap();

        assert_eq!(
            files[0].content,
            "export 'src/app.dart';\nexport 'src/spikard.dart' hide Response, createResponseFromJson;\n"
        );
        assert_eq!(
            files[1].content,
            "    #[frb(ignore)]\n    pub fn sync(self, ) -> RouteBuilder {\n    \
             #[frb(ignore)]\n    pub fn default() -> GraphQLRouteConfig {\n\
             \n#[path = \"service_api_configured.rs\"]\nmod service_api;\npub use service_api::*;\n"
        );
    }

    /// `packages/dart/test/public_api_test.dart` checks every other exported file.
    #[test]
    fn no_method_of_the_app_ends_in_an_underscore() {
        let methods: Vec<_> = APP_SOURCE
            .lines()
            .filter_map(|line| line.strip_prefix("  void "))
            .filter_map(|line| line.split_once('('))
            .map(|(name, _)| name)
            .collect();
        assert!(methods.contains(&"get"), "{methods:?}");
        assert!(methods.iter().all(|name| !name.ends_with('_')), "{methods:?}");
    }

    /// CI analyzes and runs the example, so the documentation works as long as they are equal.
    #[test]
    fn the_documentation_snippet_is_the_example() {
        assert_eq!(SNIPPET, format!("```dart\n{EXAMPLE}```\n"));
    }

    #[test]
    fn the_readme_names_the_bridge_version_of_the_pubspec() {
        let version = PUBSPEC
            .lines()
            .find_map(|line| line.strip_prefix("  flutter_rust_bridge: "))
            .unwrap();
        assert!(INSTALLATION_TEMPLATE.contains(&format!("exactly `flutter_rust_bridge` {version}")));
    }
}
