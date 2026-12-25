//! JNI checks for the HTTP extension.
//!
//! The Android package holds codecs, validation and configuration, not a server, so the JNI crate
//! exports only functions that take and return JSON. alef also renders exports for the `App` service
//! into `service.rs`. That stage calls no extension hook, so `[workspace.ownership]` in `alef.toml`
//! lists the file and the committed one holds no code.

use alef::core::backend::GeneratedFile;
use anyhow::{Result, ensure};

/// The call with which alef reads a native handle that Kotlin passes as a `jlong`.
const HANDLE_READ: &str = "Box::from_raw";

/// The call with which alef creates such a handle.
const HANDLE_WRITE: &str = "Box::into_raw";

/// Check that no export takes or returns a native handle.
///
/// alef trusts the handle: a stale one, or one of another type, is undefined behavior. No type that
/// needs a handle has a constructor in the Android package, so none may be exported.
///
/// # Errors
///
/// Returns an error if a file creates or reads a handle.
pub fn check_no_handles(files: &[GeneratedFile]) -> Result<()> {
    for file in files {
        for call in [HANDLE_READ, HANDLE_WRITE] {
            ensure!(
                !file.content.contains(call),
                "{}: alef exports a function on a native handle ({call}); add its type to \
                 [crates.kotlin_android].exclude_types in alef.toml",
                file.path.display()
            );
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_no_handles;
    use crate::emit::service_api::{crate_config, render_named, surface_with_app};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const SERVICE: &str = include_str!("../../../spikard-jni/src/service.rs");

    fn library(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("crates/spikard-jni/src/lib.rs"),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn a_library_without_handles_passes() {
        check_no_handles(&[library("fn native(self_json: JString) -> jstring {}")]).unwrap();
    }

    #[test]
    fn an_export_on_a_handle_is_an_error() {
        for call in [
            "Box::from_raw(handle as *mut App)",
            "Box::into_raw(Box::new(value)) as jlong",
        ] {
            let error = check_no_handles(&[library(call)]).unwrap_err();
            assert!(
                error
                    .to_string()
                    .starts_with("crates/spikard-jni/src/lib.rs: alef exports")
            );
        }
    }

    #[test]
    fn the_service_exports_stay_out_of_the_crate() {
        assert!(
            SERVICE.lines().all(|line| line.starts_with("//")),
            "service.rs must hold no code"
        );

        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        let rendered = render_named(&surface_with_app(), Language::Jni, &config, "service.rs").unwrap();

        let raw: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let owned = raw["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        assert!(owned.iter().any(|path| path.as_str() == rendered.path.to_str()));
    }

    #[test]
    fn the_android_package_is_one_gradle_project() {
        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        assert_eq!(
            config.package_dir(Language::KotlinAndroid).trim_end_matches('/'),
            "packages/kotlin-android"
        );
    }
}
