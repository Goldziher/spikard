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
use crate::emit::service_api;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// Package-relative destination directory for every emitted file.
const PACKAGE_DIR: &str = "packages/python/spikard";

/// A single static Python asset: (package-relative `.py` output path, file contents).
///
/// Sources carry a `.py.jinja` suffix on disk (excluded from lint/format); the emitted
/// output path drops the `.jinja` so the file lands as ordinary `.py` in the package.
const STATIC_FILES: &[(&str, &str)] = &[
    ("app.py", include_str!("../templates/pyo3/app.py.jinja")),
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

/// The service glue [`service_api::take_over`] adds for Python.
const SERVICE_GLUE: &str = "crates/spikard-py/src/service_configured.rs";

/// The last import of the service glue; [`CONFIGURED_OWNER`] goes after it.
const LAST_IMPORT: &str = "use axum::body::Body;\n";

/// Rust helpers added to the service glue: build the `App` with the configuration the host passes.
///
/// `serde_json` does not say which field it rejects, so `describe_config_error` parses the fields
/// one at a time to find it. This works because every field of `ServerConfig` has a default.
const CONFIGURED_OWNER: &str = r#"
/// Build the application with the server configuration in `config_json`, or with the defaults.
fn configured_owner(config_json: Option<&str>) -> PyResult<spikard::App> {
    let owner = spikard::App::new();
    let Some(json) = config_json else {
        return Ok(owner);
    };
    let config = serde_json::from_str::<spikard::ServerConfig>(json)
        .map_err(|error| pyo3::exceptions::PyValueError::new_err(describe_config_error(json, &error)))?;
    Ok(owner.config(config))
}

/// Describe why `json` is not a server configuration, with the name of the rejected field.
fn describe_config_error(json: &str, error: &serde_json::Error) -> String {
    let fields = serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(json).unwrap_or_default();
    for (name, value) in fields {
        let field: serde_json::Map<String, serde_json::Value> = std::iter::once((name.clone(), value)).collect();
        if let Err(error) = serde_json::from_value::<spikard::ServerConfig>(serde_json::Value::Object(field)) {
            return format!("invalid server configuration: {name}: {error}");
        }
    }
    format!("invalid server configuration: {error}")
}

"#;

/// Rewrite the Python bindings.
///
/// Compiles the service glue from [`service_api::SERVICE_FILE`]; see [`service_api::take_over`].
/// The entrypoints in that file then take the server configuration as an optional second argument.
///
/// # Errors
///
/// Returns an error if the service glue cannot be rendered or `lib.rs` has an unexpected form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    service_api::take_over(api, Language::Python, files)?;
    accept_config(api, files)
}

/// Give every service entrypoint a `config_json` parameter and apply it to the `App` it builds.
///
/// The parameter is optional, because the type stub alef writes for the entrypoints does not have it.
fn accept_config(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let entrypoints: usize = api.services.iter().map(|service| service.entrypoints.len()).sum();
    if entrypoints == 0 {
        return Ok(());
    }
    let glue = Path::new(SERVICE_GLUE);
    replace_exactly(
        files,
        glue,
        "#[pyfunction]\n",
        "#[pyfunction]\n#[pyo3(signature = (registrations, config_json=None))]\n",
        entrypoints,
    )?;
    replace_exactly(
        files,
        glue,
        "registrations: &Bound<'_, PyList>) -> PyResult<()> {",
        "registrations: &Bound<'_, PyList>, config_json: Option<String>) -> PyResult<()> {",
        entrypoints,
    )?;
    replace_exactly(
        files,
        glue,
        "let mut owner = spikard::App::new();",
        "let mut owner = configured_owner(config_json.as_deref())?;",
        entrypoints,
    )?;
    replace_exactly(files, glue, LAST_IMPORT, &format!("{LAST_IMPORT}{CONFIGURED_OWNER}"), 1)
}

/// Emit the Python HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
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

    let files = STATIC_FILES
        .iter()
        .map(|(rel, content)| GeneratedFile {
            path: PathBuf::from(PACKAGE_DIR).join(rel),
            content: (*content).to_owned(),
            generated_header: true,
        })
        .collect();

    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::{SERVICE_GLUE, STATIC_FILES, accept_config};
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::{Language, NewAlefConfig};
    use alef::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    fn entrypoint(method: &str, kind: EntrypointKind, is_async: bool) -> EntrypointDef {
        EntrypointDef {
            method: method.to_owned(),
            kind,
            is_async,
            params: Vec::new(),
            return_type: TypeRef::Unit,
            error_type: Some("AppError".to_owned()),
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
                    entrypoint("run", EntrypointKind::Run, true),
                    entrypoint("into_router", EntrypointKind::Finalize, false),
                ],
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    /// The glue alef renders for `api`, under the name `take_over` gives it.
    fn alef_glue(api: &ApiSurface) -> GeneratedFile {
        let config: NewAlefConfig = toml::from_str(ALEF_TOML).unwrap();
        let config = config
            .resolve()
            .unwrap()
            .into_iter()
            .find(|config| config.name == api.crate_name)
            .unwrap();
        let mut glue = try_get_backend(Language::Python)
            .unwrap()
            .generate_service_api(api, &config)
            .unwrap()
            .into_iter()
            .find(|file| file.path.ends_with("service.rs"))
            .unwrap();
        glue.path = PathBuf::from(SERVICE_GLUE);
        glue
    }

    #[test]
    fn every_entrypoint_applies_the_optional_configuration() {
        let api = surface_with_app();
        let mut files = vec![alef_glue(&api)];
        accept_config(&api, &mut files).unwrap();
        let glue = &files[0].content;

        for name in ["app_run", "app_into_router"] {
            let signature = format!(
                "#[pyfunction]\n#[pyo3(signature = (registrations, config_json=None))]\n\
                 pub fn {name}(_py: Python<'_>, registrations: &Bound<'_, PyList>, \
                 config_json: Option<String>) -> PyResult<()> {{"
            );
            assert_eq!(
                glue.matches(&signature).count(),
                1,
                "{name} must accept the configuration"
            );
        }
        assert_eq!(
            glue.matches("let mut owner = configured_owner(config_json.as_deref())?;")
                .count(),
            2
        );
        assert_eq!(glue.matches("let mut owner = spikard::App::new();").count(), 0);
        assert_eq!(glue.matches("fn configured_owner(").count(), 1);
        assert_eq!(glue.matches("fn describe_config_error(").count(), 1);
    }

    #[test]
    fn glue_with_an_unknown_form_stops_generation() {
        let api = surface_with_app();
        let mut glue = alef_glue(&api);
        glue.content = glue.content.replace("spikard::App::new()", "spikard::App::default()");
        let error = accept_config(&api, &mut [glue]).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expected 2 occurrences of \"let mut owner = spikard::App::new();\", found 0"),
            "{error}"
        );
    }

    #[test]
    fn a_surface_without_services_needs_no_glue() {
        accept_config(&ApiSurface::default(), &mut []).unwrap();
    }

    #[test]
    fn the_ergonomic_app_passes_its_configuration_to_both_entrypoints() {
        let (_, app) = STATIC_FILES.iter().find(|(path, _)| *path == "app.py").unwrap();
        for call in [
            "app_run(self._registrations, _config_json(self._config))",
            "app_into_router(self._registrations, _config_json(self._config))",
        ] {
            assert_eq!(app.matches(call).count(), 1, "app.py must call {call}");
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
