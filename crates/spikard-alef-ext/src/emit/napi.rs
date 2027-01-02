//! TypeScript (napi-rs) emission for HTTP extension: ergonomic App layer.
//!
//! Emits the ergonomic, typed-handler application layer for the Node.js/TypeScript binding:
//! the public `App` class (HTTP methods, zod schemas, per-route middleware, typed handlers).
//!
//! The ergonomic App assets are vendored under `templates/napi/` with a `.jinja` suffix
//! and emitted into `crates/spikard-node/`. The ergonomic layer
//! wraps the low-level service App and provides type-safe request/response handling.
//!
//! The package root is `entry.cjs`, `entry.mjs` and `entry.d.ts`, which export this one `App` and the
//! problem codes of [`problem_codes`].

use super::rewrite::replace_exactly;
use super::service_api::SERVICE_FILE;
use super::{problem, problem_codes};
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, context};
use std::path::PathBuf;

/// Package-relative destination directory for every emitted file.
///
/// This is the napi-rs package the alef Node backend emits into (holds `service.cjs`
/// and `index.js`), so the ergonomic assets can require the low-level binding.
const PACKAGE_DIR: &str = "crates/spikard-node";

/// Static ergonomic assets: (package-relative output path, file contents).
///
/// Sources carry a `.jinja` suffix on disk (excluded from lint/format); the emitted output path
/// drops the `.jinja`. No file has a per-surface context.
///
/// - `app.cjs`, `app.d.ts`: the typed `App`.
/// - `service.mjs`, `service.d.cts`: the ESM entry and the types of alef's `service.cjs`.
///
/// `service.d.cts` is not a `.d.ts` because alef also writes a `service.ts` to this directory, which
/// an extensionless import would resolve to.
const STATIC_FILES: &[(&str, &str)] = &[
    ("app.cjs", include_str!("../templates/napi/app.cjs.jinja")),
    ("app.d.ts", include_str!("../templates/napi/app.d.ts.jinja")),
    ("service.d.cts", include_str!("../templates/napi/service.d.cts.jinja")),
    ("service.mjs", include_str!("../templates/napi/service.mjs.jinja")),
];

/// The package entry: (package-relative output path, template). Each lists [`VALUE_EXPORTS`], and
/// `entry.d.ts` also [`TYPE_EXPORTS`].
///
/// alef's own entry cannot be the package root: `index.d.ts` declares the native `App`, no extension
/// hook sees `index.d.ts` or `index.mjs`, and `index-wrapper.cjs` exports the low-level `App`.
///
/// `entry.cjs` applies `binding.cjs` itself. alef adds that call to an `index.js` that `napi build`
/// wrote only while `package.json` names `./index.mjs`, which [`PACKAGE_JSON_EDITS`] removes.
const ENTRY_FILES: &[(&str, &str)] = &[
    ("entry.cjs", include_str!("../templates/napi/entry.cjs.jinja")),
    ("entry.d.ts", include_str!("../templates/napi/entry.d.ts.jinja")),
    ("entry.mjs", include_str!("../templates/napi/entry.mjs.jinja")),
];

/// Runtime names of the native module that the package root exports, besides `App`.
///
/// The lists are written out because an ES module and a declaration file must name each export. A
/// test compares them with alef's `index.d.ts`, so a new name needs a decision.
const VALUE_EXPORTS: &[&str] = &[
    "FrameOptions",
    "GraphQLRouteConfig",
    "JwtAlgorithm",
    "LifecycleHookPhase",
    "RateLimitKey",
    "ReferrerPolicy",
    "ResponseValidationMode",
    "authorizationConfigDefault",
    "backgroundJobMetadataDefault",
    "backgroundTaskConfigDefault",
    "compressionConfigDefault",
    "corsConfigDefault",
    "fullSchemaConfigDefault",
    "healthConfigDefault",
    "hstsConfigDefault",
    "jsonRpcConfigDefault",
    "openApiConfigDefault",
    "problemDetailsBadRequest",
    "problemDetailsDefault",
    "problemDetailsInternalServerError",
    "problemDetailsMethodNotAllowed",
    "problemDetailsNotFound",
    "problemDetailsWithDetail",
    "problemDetailsWithInstance",
    "queryMutationConfigDefault",
    "queryOnlyConfigDefault",
    "rateLimitConfigDefault",
    "responseDefault",
    "schemaConfigDefault",
    "schemaConfigDevelopment",
    "schemaFull",
    "schemaFullAsync",
    "schemaQueryMutation",
    "schemaQueryMutationAsync",
    "schemaQueryOnly",
    "schemaQueryOnlyAsync",
    "serverConfigDefault",
    "serverConfigDevelopment",
    "sseConfigDefault",
    "staticFilesConfigDefault",
    "webSocketConfigDefault",
];

/// Declarations of alef's `index.d.ts` that the package root exports as types only.
const TYPE_EXPORTS: &[&str] = &[
    "ApiKeyConfig",
    "AsyncApiConfig",
    "AuthorizationConfig",
    "BackgroundJobMetadata",
    "BackgroundTaskConfig",
    "CompressionConfig",
    "ContactInfo",
    "CorsConfig",
    "FullSchemaConfig",
    "GraphQLSubscriptionSnapshot",
    "HealthConfig",
    "HstsConfig",
    "JsonRpcConfig",
    "JsonRpcMethodInfo",
    "JsonValue",
    "JwtConfig",
    "JwtKeySource",
    "LicenseInfo",
    "LifecycleHookRef",
    "LifecycleHooksConfig",
    "MultipartConfig",
    "OpenApiConfig",
    "ParseRequest",
    "ParseResult",
    "ParsedChannel",
    "ParsedMessage",
    "ParsedOperation",
    "ProblemDetails",
    "ProblemFieldError",
    "QueryMutationConfig",
    "QueryOnlyConfig",
    "RateLimitConfig",
    "RequestIdConfig",
    "Response",
    "ResponseSnapshot",
    "SchemaConfig",
    "SecurityHeadersConfig",
    "SecuritySchemeInfo",
    "ServerConfig",
    "ServerInfo",
    "SnapshotError",
    "SseConfig",
    "StaticFilesConfig",
    "TestingSseEvent",
    "ThrownAppError",
    "ThrownGraphQLError",
    "ThrownSchemaError",
    "ToolInfo",
    "UploadFile",
    "ValidateRequest",
    "ValidationResponse",
    "WebSocketConfig",
    "WebSocketMessage",
];

/// Edits to the scaffolded `package.json`: make the entry files the package root, give `./service`
/// its own types and an ESM entry, publish the files above, depend on zod and run the package tests.
///
/// alef creates `package.json` once and never overwrites it. These edits cover a file that is
/// recreated; the committed file must carry the same text, which a test checks.
const PACKAGE_JSON_EDITS: &[(&str, &str)] = &[
    (
        "  \"main\": \"index-wrapper.cjs\",\n  \"types\": \"index.d.ts\",\n",
        "  \"main\": \"entry.cjs\",\n  \"types\": \"entry.d.ts\",\n",
    ),
    (
        "    \".\": {\n      \"types\": \"./index.d.ts\",\n      \"import\": \"./index.mjs\",\n      \"require\": \"./index-wrapper.cjs\",\n      \"default\": \"./index-wrapper.cjs\"\n",
        "    \".\": {\n      \"types\": \"./entry.d.ts\",\n      \"import\": \"./entry.mjs\",\n      \"require\": \"./entry.cjs\",\n      \"default\": \"./entry.cjs\"\n",
    ),
    (
        "    \"./service\": {\n      \"types\": \"./index.d.ts\",\n",
        "    \"./service\": {\n      \"types\": \"./service.d.cts\",\n      \"import\": \"./service.mjs\",\n",
    ),
    (
        "  \"files\": [\n    \"index.js\",\n    \"binding.cjs\",\n    \"index.mjs\",\n    \"index-wrapper.cjs\",\n    \"index.d.ts\",\n    \"service.cjs\",\n",
        "  \"files\": [\n    \"app.cjs\",\n    \"app.d.ts\",\n    \"entry.cjs\",\n    \"entry.d.ts\",\n    \"entry.mjs\",\n    \"http-error.cjs\",\n    \"http-error.d.ts\",\n    \"problem-code.cjs\",\n    \"problem-code.d.ts\",\n    \"index.js\",\n    \"binding.cjs\",\n    \"index.d.ts\",\n    \"service.cjs\",\n    \"service.d.cts\",\n    \"service.mjs\",\n",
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

/// Append the glue of the WebSocket and SSE routes to the service glue of [`take_over`].
///
/// [`take_over`]: crate::emit::service_api::take_over
pub fn add_stream_glue(api: &ApiSurface, files: &mut [GeneratedFile]) {
    let path = PathBuf::from(PACKAGE_DIR).join("src").join(SERVICE_FILE);
    if api.services.is_empty() {
        return;
    }
    for file in files.iter_mut().filter(|file| file.path == path) {
        file.content
            .push_str(include_str!("../templates/napi/streams.rs.jinja"));
    }
}

/// Emit the ergonomic TypeScript App layer and the package entry.
///
/// # Errors
///
/// Returns an error if a template does not render.
pub fn emit(_api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    let file = |name: &str, content: String| GeneratedFile {
        path: PathBuf::from(PACKAGE_DIR).join(name),
        content,
        generated_header: true,
    };
    let mut files: Vec<GeneratedFile> = STATIC_FILES
        .iter()
        .map(|(name, content)| file(name, (*content).to_owned()))
        .collect();
    for (name, template) in ENTRY_FILES {
        let content = env.render_str(
            template,
            context! { values => VALUE_EXPORTS.to_vec(), types => TYPE_EXPORTS.to_vec() },
        )?;
        files.push(file(name, content));
    }
    files.extend(problem_codes::node()?);
    files.extend(problem::node()?);
    Ok(files)
}

/// Rewrite the scaffolded `package.json` so that `@spikard/node` resolves to the emitted entry files.
///
/// # Errors
///
/// Returns an error if alef no longer scaffolds the text that [`PACKAGE_JSON_EDITS`] replaces.
pub fn wire_ergonomic_entry(files: &mut [GeneratedFile]) -> Result<()> {
    let path = PathBuf::from(PACKAGE_DIR).join("package.json");
    for (old, new) in PACKAGE_JSON_EDITS {
        replace_exactly(files, &path, old, new, 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{PACKAGE_JSON_EDITS, TYPE_EXPORTS, VALUE_EXPORTS, emit, wire_ergonomic_entry};
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::PathBuf;

    /// The parts of alef's scaffold that the edits touch.
    const STOCK_PACKAGE: &str = r#"{
  "main": "index-wrapper.cjs",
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
    const ALEF_DECLARATIONS: &str = include_str!("../../../spikard-node/index.d.ts");

    /// What alef declares and the package root does not export.
    ///
    /// The root exports the `TestClient` of `app.cjs` instead of the native one, which nothing can construct.
    /// `App`, `Method`, `RouteBuilder`, `appIntoRouter` and `appRun` are the low-level service API. The
    /// others belong to it or are never returned to a caller; the native module does not even use the
    /// name `GraphQLErrorInfo` for that class.
    const NOT_EXPORTED: &[&str] = &[
        "App",
        "GraphQLErrorInfo",
        "HandlerResult",
        "Method",
        "RequestData",
        "RouteBuilder",
        "TestClient",
        "appIntoRouter",
        "appRun",
    ];

    fn scaffold(package: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: PathBuf::from("crates/spikard-node/package.json"),
            content: package.to_owned(),
            generated_header: false,
        }]
    }

    fn emitted() -> BTreeMap<String, String> {
        emit(&ApiSurface::default(), &HttpExtensionConfig::default())
            .unwrap()
            .into_iter()
            .map(|file| {
                let name = file.path.file_name().unwrap().to_str().unwrap().to_owned();
                (name, file.content)
            })
            .collect()
    }

    /// The exports of a declaration file: name and whether it exists at runtime.
    fn declarations(source: &str) -> BTreeMap<&str, bool> {
        source
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("export ")?;
                let (kind, rest) = rest.strip_prefix("declare ").unwrap_or(rest).split_once(' ')?;
                let runtime = match kind {
                    "class" | "enum" | "function" | "const" => true,
                    "interface" | "type" => false,
                    _ => return None,
                };
                let name = rest.split(|c: char| !c.is_alphanumeric() && c != '_').next()?;
                (!name.is_empty()).then_some((name, runtime))
            })
            .collect()
    }

    #[test]
    fn the_scaffolded_package_resolves_to_the_entry_files() {
        let mut files = scaffold(STOCK_PACKAGE);
        wire_ergonomic_entry(&mut files).unwrap();

        for (_, new) in PACKAGE_JSON_EDITS {
            assert_eq!(files[0].content.matches(new).count(), 1, "missing: {new}");
        }
        for replaced in ["\"./index.d.ts\"", "index.mjs", "index-wrapper"] {
            assert!(!files[0].content.contains(replaced), "{replaced} is still there");
        }
    }

    #[test]
    fn a_changed_scaffold_is_an_error() {
        let error = wire_ergonomic_entry(&mut scaffold("{}")).unwrap_err();
        assert!(error.to_string().contains("check whether an alef template changed"));
    }

    #[test]
    fn the_committed_package_carries_every_edit() {
        for (_, new) in PACKAGE_JSON_EDITS {
            assert_eq!(
                COMMITTED_PACKAGE.matches(new).count(),
                1,
                "missing from the committed file: {new}"
            );
        }
    }

    #[test]
    fn every_name_alef_declares_is_exported_or_listed_as_not_exported() {
        let declared = declarations(ALEF_DECLARATIONS);
        let listed: Vec<&str> = [VALUE_EXPORTS, TYPE_EXPORTS, NOT_EXPORTED].concat();
        let unique: BTreeSet<&str> = listed.iter().copied().collect();
        assert_eq!(unique.len(), listed.len(), "a name is listed twice");
        assert_eq!(declared.keys().copied().collect::<BTreeSet<_>>(), unique);
        for name in VALUE_EXPORTS {
            assert!(
                declared[name],
                "{name} is a type, so its runtime export would be undefined"
            );
        }
    }

    #[test]
    fn the_entry_files_export_one_app_and_the_same_names() {
        let files = emitted();
        for name in VALUE_EXPORTS {
            assert!(
                files["entry.cjs"].contains(&format!("\n  {name}: native.{name},\n")),
                "{name}"
            );
            assert!(
                files["entry.mjs"].contains(&format!("\nexport const {name} = entry.{name};\n")),
                "{name}"
            );
            assert!(files["entry.d.ts"].contains(&format!("\n  {name},\n")), "{name}");
        }
        for name in TYPE_EXPORTS {
            assert!(files["entry.d.ts"].contains(&format!("\n  {name},\n")), "{name}");
        }
        assert_eq!(
            files["entry.mjs"].matches("export const ").count(),
            // `App`, `TestClient`, `HttpError`, `ProblemCode` and `problemCodeDetails` besides the native names.
            VALUE_EXPORTS.len() + 5
        );
        for name in ["HttpError", "ProblemCode", "problemCodeDetails"] {
            assert!(
                files["entry.mjs"].contains(&format!("\nexport const {name} = entry.{name};\n")),
                "{name}"
            );
        }
        assert_eq!(files["entry.cjs"].matches("\n  ProblemCode,\n").count(), 1);
        assert_eq!(
            files["entry.d.ts"]
                .matches("export { ProblemCode, problemCodeDetails } from \"./problem-code\";")
                .count(),
            1
        );
        assert_eq!(files["entry.cjs"].matches("\n  App,\n").count(), 1);
        assert!(files["entry.cjs"].contains("require(\"./binding.cjs\")(require(\"./index.js\"))"));
        assert_eq!(
            files["entry.d.ts"]
                .matches("export { App, TestClient } from \"./app\";")
                .count(),
            1
        );
    }

    #[test]
    fn the_entry_exports_every_type_of_the_app() {
        let files = emitted();
        let names = declarations(&files["app.d.ts"]);
        assert!(names.contains_key("RouteOptions"));
        for name in names.keys().filter(|name| !matches!(**name, "App" | "TestClient")) {
            assert!(files["entry.d.ts"].contains(&format!("\n  {name},\n")), "{name}");
        }
    }

    #[test]
    fn every_emitted_file_is_published() {
        let (_, rest) = COMMITTED_PACKAGE.split_once("\"files\": [").unwrap();
        let (published, _) = rest.split_once(']').unwrap();
        for name in emitted().keys() {
            assert!(published.contains(&format!("\"{name}\"")), "`files` omits {name}");
        }
    }

    #[test]
    fn the_declarations_use_no_any() {
        for (name, content) in emitted().iter().filter(|(name, _)| name.contains(".d.")) {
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
