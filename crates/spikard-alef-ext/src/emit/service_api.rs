//! A copy of alef's service glue that this extension can rewrite.
//!
//! alef writes `service.rs` in a later stage that calls no extension hook
//! (`generate_service_api_impl` in alef), so a rewrite of that file is not possible. `lib.rs`
//! does pass through `transform_emitted_files`. This module renders the same service glue, adds it
//! under another file name, and points the `service` module in `lib.rs` at it. No crate compiles
//! alef's own `service.rs`. For the C ABI crate a hand-owned file without code takes its place;
//! `[workspace.ownership]` in `alef.toml` lists it, so alef does not write it.

use super::rewrite::replace_exactly;
use alef::cli::registry::try_get_backend;
use alef::core::backend::GeneratedFile;
use alef::core::config::{Language, NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::ApiSurface;
use anyhow::{Context as _, Result};
use std::path::PathBuf;

/// The configuration file, relative to the working directory of the generator.
const ALEF_CONFIG: &str = "alef.toml";

/// The file alef renders the service glue into.
const ALEF_SERVICE_FILE: &str = "service.rs";

/// The file this extension renders the service glue into, beside [`ALEF_SERVICE_FILE`].
pub const SERVICE_FILE: &str = "service_configured.rs";

/// The module declaration alef writes into `lib.rs`.
const ALEF_MODULE: &str = "pub mod service;";

/// The replacement for [`ALEF_MODULE`]. The module keeps its name, so the registrations in `lib.rs`
/// do not change.
pub(super) const MODULE: &str = "#[path = \"service_configured.rs\"]\npub mod service;";

/// Add [`SERVICE_FILE`] to `files` and make `lib.rs` compile it as the `service` module.
///
/// The added text is what alef renders. A caller changes it with [`replace_exactly`]. Does nothing
/// for an API surface without services.
///
/// # Errors
///
/// Returns an error if `alef.toml` cannot be read or resolved, if alef renders no service glue for
/// `language`, or if `lib.rs` does not declare the `service` module exactly once.
pub fn take_over(api: &ApiSurface, language: Language, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    install(render_file(api, language, ALEF_SERVICE_FILE)?, files)
}

/// Render the file named `file_name` that alef writes for the services of `language`.
///
/// # Errors
///
/// Returns an error if `alef.toml` cannot be read or resolved, or if alef renders no such file.
pub fn render_file(api: &ApiSurface, language: Language, file_name: &str) -> Result<GeneratedFile> {
    let raw = std::fs::read_to_string(ALEF_CONFIG).with_context(|| format!("failed to read {ALEF_CONFIG}"))?;
    let config = crate_config(&raw, &api.crate_name)?;
    render_named(api, language, &config, file_name)
}

/// Resolve the configuration of one crate from the text of `alef.toml`.
pub(super) fn crate_config(raw: &str, crate_name: &str) -> Result<ResolvedCrateConfig> {
    let config: NewAlefConfig = toml::from_str(raw).with_context(|| format!("failed to parse {ALEF_CONFIG}"))?;
    config
        .resolve()
        .with_context(|| format!("failed to resolve {ALEF_CONFIG}"))?
        .into_iter()
        .find(|config| config.name == crate_name)
        .with_context(|| format!("{ALEF_CONFIG} has no crate named {crate_name:?}"))
}

/// Render the service file named `file_name` for `language` as alef does.
pub(super) fn render_named(
    api: &ApiSurface,
    language: Language,
    config: &ResolvedCrateConfig,
    file_name: &str,
) -> Result<GeneratedFile> {
    try_get_backend(language)
        .with_context(|| format!("alef has no backend for {language}"))?
        .generate_service_api(api, config)?
        .into_iter()
        .find(|file| file.path.file_name().is_some_and(|name| name == file_name))
        .with_context(|| format!("alef rendered no {file_name} for {language}"))
}

/// Add `service` under [`SERVICE_FILE`] and redirect the module declaration in the `lib.rs` beside it.
pub(super) fn install(mut service: GeneratedFile, files: &mut Vec<GeneratedFile>) -> Result<()> {
    let lib: PathBuf = service.path.with_file_name("lib.rs");
    replace_exactly(files, &lib, ALEF_MODULE, MODULE, 1)?;
    service.path.set_file_name(SERVICE_FILE);
    files.push(service);
    Ok(())
}

/// An `App` with a `route` registration and a `run` entrypoint, for the tests of the emitters.
#[cfg(test)]
pub(super) fn surface_with_route() -> ApiSurface {
    use alef::core::ir::{
        EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, RegistrationDef, ServiceDef, TypeRef,
    };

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
            registrations: vec![RegistrationDef {
                method: "route".to_owned(),
                callback_param: "handler".to_owned(),
                callback_contract: "Handler".to_owned(),
                ..RegistrationDef::default()
            }],
            entrypoints: vec![EntrypointDef {
                method: "run".to_owned(),
                kind: EntrypointKind::Run,
                is_async: true,
                params: Vec::new(),
                return_type: TypeRef::Unit,
                error_type: None,
                doc: String::new(),
            }],
            doc: String::new(),
            cfg: None,
        }],
        handler_contracts: vec![HandlerContractDef {
            trait_name: "Handler".to_owned(),
            rust_path: "spikard::Handler".to_owned(),
            dispatch: MethodDef {
                name: "call".to_owned(),
                ..MethodDef::default()
            },
            optional_methods: Vec::new(),
            wire_request_type: Some("RequestData".to_owned()),
            wire_response_type: Some("Response".to_owned()),
            dispatch_extra_params: Vec::new(),
            wire_param_name: None,
            dispatch_return_type: Some("spikard::HandlerResult".to_owned()),
            response_adapter: Some("spikard::handler_result_from_response".to_owned()),
            doc: String::new(),
        }],
        ..ApiSurface::default()
    }
}

/// The same `App` without a registration or a handler contract.
#[cfg(test)]
pub(super) fn surface_with_app() -> ApiSurface {
    let mut api = surface_with_route();
    api.handler_contracts.clear();
    for service in &mut api.services {
        service.registrations.clear();
    }
    api
}

#[cfg(test)]
mod tests {
    use super::{ALEF_SERVICE_FILE, crate_config, install, render_named, surface_with_app, take_over};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::ApiSurface;
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    #[test]
    fn the_service_module_is_compiled_from_the_added_file() {
        let mut files = vec![file("src/lib.rs", "pub mod other;\npub mod service;\nfn init() {}\n")];
        install(file("src/service.rs", "glue"), &mut files).unwrap();

        assert_eq!(files.len(), 2);
        assert_eq!(
            files[0].content,
            "pub mod other;\n#[path = \"service_configured.rs\"]\npub mod service;\nfn init() {}\n"
        );
        assert_eq!(files[1].path, Path::new("src/service_configured.rs"));
        assert_eq!(files[1].content, "glue");
    }

    #[test]
    fn a_library_without_the_service_module_is_an_error() {
        let mut files = vec![file("src/lib.rs", "pub mod other;\n")];
        let error = install(file("src/service.rs", "glue"), &mut files).unwrap_err();

        assert!(error.to_string().starts_with("src/lib.rs: expected 1 occurrences"));
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, "pub mod other;\n");
    }

    #[test]
    fn alef_renders_the_glue_beside_the_committed_library() {
        let api = surface_with_app();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        for (language, path) in [
            (Language::Python, "crates/spikard-py/src/service.rs"),
            (Language::Ruby, "packages/ruby/ext/spikard_rb/src/service.rs"),
        ] {
            let service = render_named(&api, language, &config, ALEF_SERVICE_FILE).unwrap();
            assert_eq!(service.path, Path::new(path));
            assert_eq!(
                service.content.matches("let mut owner = spikard::App::new();").count(),
                1,
                "{language}: the glue must build the owner once per entrypoint"
            );
        }
    }

    #[test]
    fn an_unknown_crate_is_an_error() {
        let error = crate_config(ALEF_TOML, "absent").unwrap_err();
        assert_eq!(error.to_string(), "alef.toml has no crate named \"absent\"");
    }

    #[test]
    fn a_surface_without_services_changes_nothing() {
        let mut files = vec![file("src/lib.rs", "pub mod other;\n")];
        take_over(&ApiSurface::default(), Language::Python, &mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, "pub mod other;\n");
    }
}
