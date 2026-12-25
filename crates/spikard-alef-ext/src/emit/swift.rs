//! Swift (swift-bridge) emission for the HTTP extension: a working server configuration.
//!
//! The `App.swift` that alef writes passes the address of the app to `spikard_app_config`, which takes
//! a handle, and ignores the result, so `config(host:port:)` changes nothing. It also imports C ABI
//! symbols that the swift-bridge library does not define itself. alef writes that file in a stage that
//! calls no extension hook. This module adds the corrected text under another name, and both
//! `Package.swift` files exclude the original. It also repairs the Rust half: a rejected route was
//! reported as registered, and an unreadable handler reply was sent as an empty 200.

use super::rewrite::replace_exactly;
use super::service_api::render_file;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::Path;

/// The file alef writes, which the package manifests exclude.
const ALEF_APP_FILE: &str = "App.swift";

/// The file this module adds beside [`ALEF_APP_FILE`].
const APP_FILE: &str = "ConfiguredApp.swift";

const CALLBACKS: &str = "packages/swift/rust/src/extern_callbacks.rs";

const ALEF_CONFIG_IMPORTS: &str = r#"@_silgen_name("spikard_server_config_from_json")
private func _spikard_server_config_from_json(_ json: UnsafePointer<CChar>) -> UnsafeMutableRawPointer?

@_silgen_name("spikard_server_config_free")
private func _spikard_server_config_free(_ ptr: UnsafeMutableRawPointer?)

@_silgen_name("spikard_app_config")
private func _spikard_app_config(_ app: OpaquePointer, _ config: UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer?
"#;
const CONFIG_IMPORT: &str = r#"@_silgen_name("app_config_from_json")
private func _app_config_from_json(_ app: OpaquePointer, _ json: UnsafePointer<CChar>) -> Int32
"#;

const ALEF_CONFIG_CREATE: &str = r#"        // Call FFI to create ServerConfig from JSON (null-terminated C string)
        let serverConfig = configJson.withCString { cStr in
            _spikard_server_config_from_json(cStr)
        }
        guard serverConfig != nil else {
            throw ServiceError.runtime("Failed to create ServerConfig from JSON")
        }
        defer {
            // Free the ServerConfig after applying it
            _spikard_server_config_free(serverConfig)
        }

"#;

const ALEF_CONFIG_APPLY: &str = "        let _ = _spikard_app_config(innerPtr, serverConfig)\n";
const CONFIG_APPLY: &str = r#"        guard configJson.withCString({ _app_config_from_json(innerPtr, $0) }) == 0 else {
            throw ServiceError.runtime("The app did not accept the server configuration")
        }
"#;

const ALEF_DISCARD: &str = "        \
        // Discard the registration result — the host-side wrapper conveys errors via\n        \
        // status code only at this boundary; richer reporting is the service's job.\n        \
        let _ = service.route(";
const REGISTER: &str = "        let registered = service.route(";

const ALEF_REGISTERED: &str = "\n        );\n        0\n    })\n";
const REGISTERED: &str = "\n        );\n        i32::from(registered.is_err())\n    })\n";

const ALEF_REPLY: &str = "            \
            let resp: spikard::Response = serde_json::from_str(&resp_str)\n                \
            .unwrap_or_else(|_| spikard::Response::default());\n            \
            let outcome: Result<spikard::Response, Box<dyn std::error::Error + Send + Sync>> = Ok(resp);\n";
const REPLY: &str = "            \
            let outcome: Result<spikard::Response, Box<dyn std::error::Error + Send + Sync>> =\n                \
            serde_json::from_str(&resp_str).map_err(Into::into);\n";

/// Applies a JSON `ServerConfig` to the app. It is outside `lib.rs` for the reason alef gives in the
/// header of the file it is added to.
const CONFIG_FUNCTION: &str = r#"
/// Apply the `ServerConfig` document `json` to `app`. Returns 0, or 1 if the document is invalid or
/// the app already ran.
#[allow(improper_ctypes_definitions)]
#[unsafe(no_mangle)]
pub extern "C" fn app_config_from_json(app: *mut App, json: *const std::ffi::c_char) -> i32 {
    if app.is_null() || json.is_null() {
        return 1;
    }
    // SAFETY: the caller passes the address of a live app, as for `app_route_via_callback`.
    let app = unsafe { &mut *app };
    // SAFETY: the caller passes a NUL-terminated string that outlives this call.
    let json = unsafe { std::ffi::CStr::from_ptr(json) };
    let Ok(config) = serde_json::from_slice::<spikard::ServerConfig>(json.to_bytes()) else {
        return 1;
    };
    let mut inner = app.inner.blocking_lock();
    let Some(service) = inner.take() else {
        return 1;
    };
    *inner = Some(service.config(config));
    0
}
"#;

/// Emit no file. [`transform`] adds the Swift source, because it is a rewrite of alef output.
///
/// # Errors
///
/// Never fails; always returns `Ok(vec![])`.
pub const fn emit(_api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    Ok(vec![])
}

/// Add the corrected `App` and repair the Rust callback glue. Does nothing without services.
///
/// # Errors
///
/// Returns an error if alef renders no `App.swift`, or if one of the files does not hold the text to
/// replace.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    files.push(configured_app(render_file(api, Language::Swift, ALEF_APP_FILE)?)?);
    repair_callbacks(files)
}

fn configured_app(mut app: GeneratedFile) -> Result<GeneratedFile> {
    app.path.set_file_name(APP_FILE);
    let path = app.path.clone();
    let mut files = [app];
    for (old, new) in [
        (ALEF_CONFIG_IMPORTS, CONFIG_IMPORT),
        (ALEF_CONFIG_CREATE, ""),
        (ALEF_CONFIG_APPLY, CONFIG_APPLY),
    ] {
        replace_exactly(&mut files, &path, old, new, 1)?;
    }
    let [app] = files;
    Ok(app)
}

fn repair_callbacks(files: &mut [GeneratedFile]) -> Result<()> {
    let path = Path::new(CALLBACKS);
    for (old, new) in [
        (ALEF_DISCARD, REGISTER),
        (ALEF_REGISTERED, REGISTERED),
        (ALEF_REPLY, REPLY),
    ] {
        replace_exactly(files, path, old, new, 1)?;
    }
    for file in files.iter_mut().filter(|file| file.path == path) {
        file.content.push_str(CONFIG_FUNCTION);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ALEF_APP_FILE, APP_FILE, CALLBACKS, configured_app, repair_callbacks};
    use crate::emit::service_api::{crate_config, render_named};
    use alef::cli::registry::try_get_backend;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, HandlerContractDef, MethodDef, RegistrationDef, ServiceDef};
    use std::path::Path;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const PUBLISHED_MANIFEST: &str = include_str!("../../../../Package.swift");
    const DEVELOPMENT_MANIFEST: &str = include_str!("../../../../packages/swift/Package.swift");
    const README_TEMPLATE: &str = include_str!("../../../../templates/readme/language_package.md");
    const INSTALLATION_TEMPLATE: &str = include_str!("../../../../templates/readme/partials/installation.md.jinja");

    fn surface() -> ApiSurface {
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
                entrypoints: Vec::new(),
                doc: String::new(),
                cfg: None,
            }],
            handler_contracts: vec![HandlerContractDef {
                trait_name: "Handler".to_owned(),
                rust_path: "spikard::Handler".to_owned(),
                dispatch: MethodDef::default(),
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

    #[test]
    fn the_added_app_applies_the_configuration_through_the_bridge_library() {
        let api = surface();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let app = configured_app(render_named(&api, Language::Swift, &config, ALEF_APP_FILE).unwrap()).unwrap();

        assert_eq!(app.path, Path::new("packages/swift/Sources/Spikard").join(APP_FILE));
        assert!(!app.content.contains("spikard_"), "no C ABI symbol may remain");
        assert_eq!(app.content.matches("_app_config_from_json(").count(), 2);
    }

    #[test]
    fn the_callback_glue_reports_rejected_routes_and_unreadable_replies() {
        let api = surface();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let mut files = try_get_backend(Language::Swift)
            .unwrap()
            .generate_bindings(&api, &config)
            .unwrap();
        repair_callbacks(&mut files).unwrap();

        let callbacks = &files
            .iter()
            .find(|file| file.path == Path::new(CALLBACKS))
            .unwrap()
            .content;
        assert!(callbacks.contains("i32::from(registered.is_err())"));
        assert!(!callbacks.contains("Response::default()"));
        assert_eq!(
            callbacks.matches("pub extern \"C\" fn app_config_from_json(").count(),
            1
        );
    }

    #[test]
    fn both_manifests_compile_the_added_app_and_not_the_original() {
        for manifest in [PUBLISHED_MANIFEST, DEVELOPMENT_MANIFEST] {
            assert_eq!(manifest.matches("exclude: [\"LICENSE\", \"App.swift\"]").count(), 1);
        }
    }

    /// SwiftPM refuses a dependency that uses unsafe build flags.
    #[test]
    fn the_published_manifest_links_the_release_bundle_without_unsafe_flags() {
        assert!(!PUBLISHED_MANIFEST.contains("unsafeFlags"));
        assert_eq!(PUBLISHED_MANIFEST.matches(".binaryTarget(").count(), 1);
    }

    /// The release workflow replaces both tokens. `alef sync-versions` writes a literal version over
    /// its own token, but the checksum of a release exists only after its build.
    #[test]
    fn the_published_manifest_holds_a_token_for_the_version_and_the_checksum() {
        assert_eq!(
            PUBLISHED_MANIFEST
                .matches("releases/download/v__SPIKARD_RELEASE_VERSION__/")
                .count(),
            1
        );
        assert_eq!(
            PUBLISHED_MANIFEST
                .matches("checksum: \"__ALEF_SWIFT_CHECKSUM__\"")
                .count(),
            1
        );
    }

    #[test]
    fn the_readme_names_the_platforms_of_the_manifests() {
        for manifest in [PUBLISHED_MANIFEST, DEVELOPMENT_MANIFEST] {
            assert!(manifest.contains("    .macOS(.v13),\n    .iOS(.v16),\n"));
        }
        for template in [README_TEMPLATE, INSTALLATION_TEMPLATE] {
            assert_eq!(template.matches("macOS 13+, iOS 16+").count(), 1);
        }
    }
}
