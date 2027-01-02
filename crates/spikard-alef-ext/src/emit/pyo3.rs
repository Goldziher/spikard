//! Python (`PyO3`) emission for the HTTP extension.
//!
//! Emits the ergonomic, typed-handler application layer for the Python binding:
//! the public `App` class (verb decorators + DTO binding), the parameter markers
//! (`Body`/`Query`/`Cookie`/`Header`/`Path`), and the pure-Python introspection and
//! type-conversion runtime that bridges the Rust `PyHandlerBridge` contract.
//!
//! The assets are vendored under `templates/pyo3/` with a `.py.jinja` suffix (so the
//! repo's `**/*.jinja` lint/format exclusion covers them without touching `poly.toml`)
//! and emitted verbatim as `.py` files into `packages/python/spikard/`. The ergonomic
//! layer introspects handlers at runtime, so no per-route wiring is required from the
//! `ApiSurface`.

use crate::config::HttpExtensionConfig;
use crate::emit::rewrite::replace_exactly;
use crate::emit::{problem_codes, service_api};
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::PathBuf;

/// Package-relative destination directory for every emitted file.
const PACKAGE_DIR: &str = "packages/python/spikard";

/// A single static Python asset: (package-relative `.py` output path, file contents).
///
/// Sources carry a `.py.jinja` suffix on disk (excluded from lint/format); the emitted
/// output path drops the `.jinja` so the file lands as ordinary `.py` in the package.
const STATIC_FILES: &[(&str, &str)] = &[
    ("app.py", include_str!("../templates/pyo3/app.py.jinja")),
    ("streams.py", include_str!("../templates/pyo3/streams.py.jinja")),
    ("params.py", include_str!("../templates/pyo3/params.py.jinja")),
    (
        "datastructures.py",
        include_str!("../templates/pyo3/datastructures.py.jinja"),
    ),
    ("schema.py", include_str!("../templates/pyo3/schema.py.jinja")),
    (
        "introspection.py",
        include_str!("../templates/pyo3/introspection.py.jinja"),
    ),
    (
        "_internal/__init__.py",
        include_str!("../templates/pyo3/_internal/__init__.py.jinja"),
    ),
    (
        "_internal/converters.py",
        include_str!("../templates/pyo3/_internal/converters.py.jinja"),
    ),
    (
        "_internal/serialization.py",
        include_str!("../templates/pyo3/_internal/serialization.py.jinja"),
    ),
    (
        "_internal/json_schema.py",
        include_str!("../templates/pyo3/_internal/json_schema.py.jinja"),
    ),
    (
        "_internal/field_definition.py",
        include_str!("../templates/pyo3/_internal/field_definition.py.jinja"),
    ),
    (
        "_internal/runtime.py",
        include_str!("../templates/pyo3/_internal/runtime.py.jinja"),
    ),
    (
        "_internal/parsed_signature.py",
        include_str!("../templates/pyo3/_internal/parsed_signature.py.jinja"),
    ),
    (
        "_internal/constraints.py",
        include_str!("../templates/pyo3/_internal/constraints.py.jinja"),
    ),
    (
        "_internal/types.py",
        include_str!("../templates/pyo3/_internal/types.py.jinja"),
    ),
    (
        "_internal/utils.py",
        include_str!("../templates/pyo3/_internal/utils.py.jinja"),
    ),
];

/// Where alef writes its own service glue. Nothing compiles that file.
const ALEF_SERVICE_GLUE: &str = "crates/spikard-py/src/service.rs";

/// The last function `lib.rs` registers from the `service` module.
const REGISTRATION: &str = "m.add_function(wrap_pyfunction!(service::app_into_router, m)?)?;";

/// [`REGISTRATION`] and the functions that alef does not know about: the one of `spikard.TestClient`
/// and the one that reads a JWT key with its secret.
const REGISTRATIONS: &str = "m.add_function(wrap_pyfunction!(service::app_into_router, m)?)?;\n    \
    m.add_function(wrap_pyfunction!(service::test_server_start, m)?)?;\n    \
    m.add_function(wrap_pyfunction!(service::jwt_key_source_json, m)?)?;";

/// Rewrite the Python bindings.
///
/// Adds the service glue of this extension beside the one alef writes and makes `lib.rs` compile it;
/// see [`service_api::install`]. alef's glue cannot run an async handler on the event loop of the
/// application: it awaits the coroutine on a Tokio worker, where no asyncio loop is running.
///
/// # Errors
///
/// Returns an error if `lib.rs` does not declare the `service` module or register `app_into_router`
/// exactly once.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    let glue = GeneratedFile {
        path: PathBuf::from(ALEF_SERVICE_GLUE),
        content: include_str!("../templates/pyo3/service.rs.jinja").to_owned(),
        generated_header: true,
    };
    let lib = glue.path.with_file_name("lib.rs");
    service_api::install(glue, files)?;
    replace_exactly(files, &lib, REGISTRATION, REGISTRATIONS, 1)
}

/// Emit the Python HTTP extension files.
///
/// # Errors
///
/// Returns an error if the problem code template does not render.
pub fn emit(_api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    if !cfg.lifecycle_hooks.is_empty() {
        tracing::debug!(
            "lifecycle hook emission not implemented for pyo3 ({} hooks)",
            cfg.lifecycle_hooks.len()
        );
    }
    if !cfg.error_types.is_empty() {
        tracing::debug!(
            "error type emission not implemented for pyo3 ({} types)",
            cfg.error_types.len()
        );
    }

    let mut files: Vec<GeneratedFile> = STATIC_FILES
        .iter()
        .map(|(rel, content)| GeneratedFile {
            path: PathBuf::from(PACKAGE_DIR).join(rel),
            content: (*content).to_owned(),
            generated_header: true,
        })
        .collect();
    files.extend(problem_codes::python()?);

    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{STATIC_FILES, transform};
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::{ApiSurface, MethodDef, ServiceDef};
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    /// The library root alef renders for this repository.
    const COMMITTED_LIB: &str = include_str!("../../../spikard-py/src/lib.rs");

    fn surface_with_app() -> ApiSurface {
        ApiSurface {
            crate_name: "spikard".to_owned(),
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: MethodDef::default(),
                configurators: Vec::new(),
                registrations: Vec::new(),
                entrypoints: Vec::new(),
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    fn lib_rs(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("crates/spikard-py/src/lib.rs"),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    fn static_file(path: &str) -> &'static str {
        STATIC_FILES.iter().find(|(name, _)| *name == path).unwrap().1
    }

    fn glue() -> String {
        let mut files = vec![lib_rs(&format!("pub mod service;\n    {}\n", super::REGISTRATION))];
        transform(&surface_with_app(), &mut files).unwrap();
        assert_eq!(
            files[0].content,
            format!(
                "#[path = \"service_configured.rs\"]\npub mod service;\n    {}\n",
                super::REGISTRATIONS
            )
        );
        assert_eq!(files.len(), 2);
        assert_eq!(
            files[1].path,
            PathBuf::from("crates/spikard-py/src/service_configured.rs")
        );
        files.remove(1).content
    }

    #[test]
    fn the_glue_defines_every_function_lib_rs_registers() {
        let registered: Vec<&str> = COMMITTED_LIB
            .split("wrap_pyfunction!(service::")
            .skip(1)
            .filter_map(|rest| rest.split(',').next())
            .collect();
        assert_eq!(
            registered,
            ["app_run", "app_into_router", "test_server_start", "jwt_key_source_json"]
        );
        let glue = glue();
        for name in registered {
            assert_eq!(glue.matches(&format!("pub fn {name}(")).count(), 1, "{name}");
        }
    }

    #[test]
    fn a_library_without_the_service_module_stops_generation() {
        assert!(transform(&surface_with_app(), &mut vec![lib_rs("fn init() {}\n")]).is_err());
    }

    #[test]
    fn a_surface_without_services_needs_no_glue() {
        transform(&ApiSurface::default(), &mut Vec::new()).unwrap();
    }

    #[test]
    fn the_python_app_matches_the_signatures_of_the_glue() {
        let app = static_file("app.py");
        for call in [
            "app_run(self._registrations, config_json, runtime)",
            "app_into_router(self._registrations, _config_json(self._config))",
        ] {
            assert_eq!(app.matches(call).count(), 1, "app.py must call {call}");
        }
        let glue = glue();
        assert!(glue.contains("signature = (registrations, config_json, runtime)"));
        assert!(glue.contains("signature = (registrations, config_json=None)"));

        let runtime = static_file("_internal/runtime.py");
        for (read_by_rust, defined_in_python) in [
            ("getattr(\"loop\")", "def loop(self)"),
            ("getattr(\"run_batch\")", "def run_batch(self"),
            ("getattr(\"sync_workers\")", "self.sync_workers = "),
        ] {
            assert_eq!(glue.matches(read_by_rust).count(), 1, "{read_by_rust}");
            assert_eq!(runtime.matches(defined_in_python).count(), 1, "{defined_in_python}");
        }
    }

    #[test]
    fn no_file_blocks_a_thread_on_a_coroutine() {
        for (path, source) in STATIC_FILES {
            assert!(!source.contains("run_coroutine_threadsafe"), "{path}");
        }
    }

    #[test]
    fn app_py_is_the_only_file_that_defines_an_app() {
        let config: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let owned = config["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        assert!(
            owned
                .iter()
                .any(|path| path.as_str() == Some("packages/python/spikard/service.py"))
        );
        let service = include_str!("../../../../packages/python/spikard/service.py");
        assert!(service.contains("from .app import App"));

        let sources = STATIC_FILES.iter().copied().chain([("service.py", service)]);
        let defining: Vec<&str> = sources
            .filter(|(_, source)| source.lines().any(|line| line.trim_start().starts_with("class App")))
            .map(|(path, _)| path)
            .collect();
        assert_eq!(defining, ["app.py"]);
    }
}
