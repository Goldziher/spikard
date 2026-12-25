//! TypeScript (napi-rs) emission for HTTP extension: ergonomic App layer.
//!
//! Emits the ergonomic, typed-handler application layer for the Node.js/TypeScript binding:
//! the public `App` class (HTTP methods, zod schemas, per-route middleware, typed handlers).
//!
//! The ergonomic App assets are vendored under `templates/napi/` with a `.jinja` suffix
//! and emitted verbatim into `crates/spikard-node/`. The ergonomic layer
//! wraps the low-level service App and provides type-safe request/response handling.

use super::rewrite::replace_exactly;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::PathBuf;

/// Package-relative destination directory for every emitted file.
///
/// This is the real napi-rs package the alef Node backend emits into (holds
/// `index-wrapper.cjs`, `service.cjs`, `index.js`), so the ergonomic assets land
/// alongside the low-level binding and the entry re-export can reach them.
const PACKAGE_DIR: &str = "crates/spikard-node";

/// Static ergonomic assets: (package-relative output path, file contents).
///
/// Sources carry a `.jinja` suffix on disk (excluded from lint/format); the emitted output path
/// drops the `.jinja`. No file has a per-surface context.
///
/// - `app.cjs`, `app.d.ts`: the typed `App`.
/// - `service.mjs`, `service.d.cts`: the ESM entry and the types of alef's `service.cjs`.
/// - `index-wrapper.d.cts`: the types of the package entry, `index-wrapper.cjs`. alef's `index.d.ts`
///   cannot be that file: it declares the native `App`, which the typed one replaces at runtime.
///
/// The two `.d.cts` files are not `.d.ts` because alef also writes a `service.ts` to this directory,
/// which an extensionless import would resolve to.
const STATIC_FILES: &[(&str, &str)] = &[
    ("app.cjs", include_str!("../templates/napi/app.cjs.jinja")),
    ("app.d.ts", include_str!("../templates/napi/app.d.ts.jinja")),
    (
        "index-wrapper.d.cts",
        include_str!("../templates/napi/index-wrapper.d.cts.jinja"),
    ),
    ("service.d.cts", include_str!("../templates/napi/service.d.cts.jinja")),
    ("service.mjs", include_str!("../templates/napi/service.mjs.jinja")),
];

/// Edits to the scaffolded `index-wrapper.cjs`: export the typed `App` last, so that it replaces the
/// low-level one.
const WRAPPER_EDITS: &[(&str, &str)] = &[
    (
        "const _service = require(\"./service.cjs\");\n",
        "const _service = require(\"./service.cjs\");\nconst _app = require(\"./app.cjs\");\n",
    ),
    ("..._service };", "..._service, ..._app };"),
];

/// Edits to the scaffolded `package.json`: point the types at the merged declarations, give
/// `./service` its own types and an ESM entry, publish the files above, depend on zod and run the
/// package tests.
///
/// alef creates `package.json` once and never overwrites it. These edits cover a file that is
/// recreated; the committed file must carry the same text, which a test checks.
const PACKAGE_JSON_EDITS: &[(&str, &str)] = &[
    (
        "  \"types\": \"index.d.ts\",\n",
        "  \"types\": \"index-wrapper.d.cts\",\n",
    ),
    (
        "    \".\": {\n      \"types\": \"./index.d.ts\",\n",
        "    \".\": {\n      \"types\": \"./index-wrapper.d.cts\",\n",
    ),
    (
        "    \"./service\": {\n      \"types\": \"./index.d.ts\",\n",
        "    \"./service\": {\n      \"types\": \"./service.d.cts\",\n      \"import\": \"./service.mjs\",\n",
    ),
    (
        "  \"files\": [\n    \"index.js\",\n",
        "  \"files\": [\n    \"app.cjs\",\n    \"app.d.ts\",\n    \"index.js\",\n",
    ),
    (
        "    \"index-wrapper.cjs\",\n    \"index.d.ts\",\n    \"service.cjs\",\n",
        "    \"index-wrapper.cjs\",\n    \"index-wrapper.d.cts\",\n    \"index.d.ts\",\n    \"service.cjs\",\n    \"service.d.cts\",\n    \"service.mjs\",\n",
    ),
    (
        "  \"optionalDependencies\": {\n",
        "  \"dependencies\": {\n    \"zod\": \"^3.25.0 || ^4.0.0\"\n  },\n  \"optionalDependencies\": {\n",
    ),
    (
        "  \"scripts\": {\n",
        "  \"scripts\": {\n    \"test\": \"vitest run --testTimeout=60000 --hookTimeout=60000\",\n",
    ),
    (
        "  \"devDependencies\": {\n",
        "  \"devDependencies\": {\n    \"vitest\": \"^5.0.3\",\n",
    ),
];

/// Emit the ergonomic TypeScript App layer.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(_api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    Ok(STATIC_FILES
        .iter()
        .map(|(rel, content)| GeneratedFile {
            path: PathBuf::from(PACKAGE_DIR).join(rel),
            content: (*content).to_owned(),
            generated_header: true,
        })
        .collect())
}

/// Rewrite the scaffolded Node entry files so that `@spikard/node` exports the typed `App`, at
/// runtime and in its types.
///
/// # Errors
///
/// Returns an error if alef no longer scaffolds the text that [`WRAPPER_EDITS`] and
/// [`PACKAGE_JSON_EDITS`] replace.
pub fn wire_ergonomic_entry(files: &mut [GeneratedFile]) -> Result<()> {
    for (name, edits) in [
        ("index-wrapper.cjs", WRAPPER_EDITS),
        ("package.json", PACKAGE_JSON_EDITS),
    ] {
        let path = PathBuf::from(PACKAGE_DIR).join(name);
        for (old, new) in edits {
            replace_exactly(files, &path, old, new, 1)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{PACKAGE_JSON_EDITS, STATIC_FILES, WRAPPER_EDITS, emit, wire_ergonomic_entry};
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;
    use std::path::PathBuf;

    /// The parts of alef's scaffold that the edits touch.
    const STOCK_WRAPPER: &str = "const _native = require(\"./index.js\");\nconst _service = require(\"./service.cjs\");\nmodule.exports = { ..._native, ..._service };\n";
    const STOCK_PACKAGE: &str = r#"{
  "types": "index.d.ts",
  "exports": {
    ".": {
      "types": "./index.d.ts",
      "import": "./index.mjs",
      "require": "./index-wrapper.cjs",
      "default": "./index-wrapper.cjs"
    },
    "./service": {
      "types": "./index.d.ts",
      "require": "./service.cjs",
      "default": "./service.cjs"
    }
  },
  "files": [
    "index.js",
    "binding.cjs",
    "index.mjs",
    "index-wrapper.cjs",
    "index.d.ts",
    "service.cjs",
    "*.node"
  ],
  "optionalDependencies": {
  },
  "scripts": {
    "build": "napi build"
  },
  "devDependencies": {
    "@napi-rs/cli": "^3.10.8"
  }
}
"#;
    const COMMITTED_PACKAGE: &str = include_str!("../../../spikard-node/package.json");
    const COMMITTED_WRAPPER: &str = include_str!("../../../spikard-node/index-wrapper.cjs");

    fn scaffold(wrapper: &str, package: &str) -> Vec<GeneratedFile> {
        [("index-wrapper.cjs", wrapper), ("package.json", package)]
            .into_iter()
            .map(|(name, content)| GeneratedFile {
                path: PathBuf::from("crates/spikard-node").join(name),
                content: content.to_owned(),
                generated_header: false,
            })
            .collect()
    }

    #[test]
    fn the_scaffolded_package_exports_the_typed_app_and_its_types() {
        let mut files = scaffold(STOCK_WRAPPER, STOCK_PACKAGE);
        wire_ergonomic_entry(&mut files).unwrap();

        assert!(
            files[0]
                .content
                .ends_with("module.exports = { ..._native, ..._service, ..._app };\n")
        );
        for (_, new) in PACKAGE_JSON_EDITS {
            assert_eq!(files[1].content.matches(new).count(), 1, "missing: {new}");
        }
        assert!(!files[1].content.contains("\"./index.d.ts\""));
    }

    #[test]
    fn a_changed_scaffold_is_an_error() {
        let mut files = scaffold(STOCK_WRAPPER, "{}");
        let error = wire_ergonomic_entry(&mut files).unwrap_err();
        assert!(error.to_string().contains("check whether an alef template changed"));
    }

    #[test]
    fn the_committed_entry_files_carry_every_edit() {
        for (committed, edits) in [
            (COMMITTED_PACKAGE, PACKAGE_JSON_EDITS),
            (COMMITTED_WRAPPER, WRAPPER_EDITS),
        ] {
            for (_, new) in edits {
                assert_eq!(
                    committed.matches(new).count(),
                    1,
                    "missing from the committed file: {new}"
                );
            }
        }
    }

    #[test]
    fn every_emitted_file_is_published() {
        let (_, rest) = COMMITTED_PACKAGE.split_once("\"files\": [").unwrap();
        let (published, _) = rest.split_once(']').unwrap();
        for file in emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap() {
            let name = file.path.file_name().unwrap().to_str().unwrap();
            assert!(published.contains(&format!("\"{name}\"")), "`files` omits {name}");
        }
    }

    #[test]
    fn the_declarations_use_no_any() {
        for (name, content) in STATIC_FILES.iter().filter(|(name, _)| name.contains(".d.")) {
            let code = content
                .lines()
                .filter(|line| !line.trim_start().starts_with(['*', '/']));
            let hits: Vec<_> = code
                .filter(|line| {
                    line.split(|c: char| !c.is_alphanumeric() && c != '_')
                        .any(|word| word == "any")
                })
                .collect();
            assert!(hits.is_empty(), "{name}: {hits:?}");
        }
    }
}
