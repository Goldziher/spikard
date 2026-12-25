//! JNI checks for the HTTP extension.
//!
//! The Android package holds codecs, validation and configuration, not a server, so the JNI crate
//! exports only functions that take and return JSON. alef also renders exports for the `App` service
//! into `service.rs`. That stage calls no extension hook, so `[workspace.ownership]` in `alef.toml`
//! lists the file and the committed one holds no code.

use alef::core::backend::GeneratedFile;
use anyhow::{Result, ensure};

/// The start of the signature of every export. The header comment of the file names the same words, but
/// no symbol.
const EXPORT: &str = "extern \"system\" fn Java_";

/// The helper that runs the body of an export and turns a panic into an exception.
const PANIC_GUARD: &str = "run_or_throw(";

/// The call in that helper that contains the panic.
const CATCH: &str = "std::panic::catch_unwind(";

/// What alef writes where it creates, reads or frees a native handle, which Kotlin holds as a `Long`.
const HANDLE_USES: [&str; 5] = [
    "Box::from_raw(",
    "Box::into_raw(",
    " as *mut ",
    " as *const ",
    ".into_raw() as jlong",
];

/// Check that no export of the JNI crate uses a native handle or lets a panic through.
///
/// No export may take or return a native handle. alef trusts the handle: a stale one, or one of
/// another type, is undefined behavior. No type that needs a handle has a constructor in the Android
/// package, so none may be exported. Every export must also contain a panic of the Rust core.
///
/// # Errors
///
/// Returns an error if a file uses a handle, if an export has no panic guard, or if no file has an
/// export. The last case means that alef changed the form of the exports, so this check sees none.
pub fn check_exports(files: &[GeneratedFile]) -> Result<()> {
    let mut exports = 0;
    for file in files {
        exports += check_file(file)?;
    }
    ensure!(
        exports > 0,
        "alef rendered no JNI export; check whether an alef template changed"
    );
    Ok(())
}

/// Check one file and return the number of its exports.
fn check_file(file: &GeneratedFile) -> Result<usize> {
    let path = file.path.display();
    for text in HANDLE_USES {
        ensure!(
            !file.content.contains(text),
            "{path}: alef exports a function on a native handle ({text:?}); add its type to \
             [crates.kotlin_android].exclude_types in alef.toml"
        );
    }
    let exports: Vec<&str> = file.content.split(EXPORT).skip(1).collect();
    for export in &exports {
        ensure!(
            export.contains(PANIC_GUARD),
            "{path}: the export Java_{} has no panic guard",
            export.split('(').next().unwrap_or_default()
        );
    }
    ensure!(
        exports.is_empty() || file.content.contains(CATCH),
        "{path}: the panic guard of the exports does not call catch_unwind"
    );
    Ok(exports.len())
}

#[cfg(test)]
mod tests {
    use super::{EXPORT, check_exports};
    use crate::emit::service_api::{crate_config, render_named, surface_with_app};
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, FunctionDef, MethodDef, ReceiverKind, TypeDef};
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const LIBRARY: &str = include_str!("../../../spikard-jni/src/lib.rs");
    const SERVICE: &str = include_str!("../../../spikard-jni/src/service.rs");
    const GUARD: &str = "fn run_or_throw() { std::panic::catch_unwind(f) }\n";

    fn library(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("crates/spikard-jni/src/lib.rs"),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    fn export(name: &str, body: &str) -> String {
        format!("pub unsafe {EXPORT}{name}(env: EnvUnowned) {{ {body} }}\n")
    }

    /// What alef renders for a function and for a type that needs a handle.
    fn rendered(type_name: &str) -> Vec<GeneratedFile> {
        let api = ApiSurface {
            crate_name: "spikard".to_owned(),
            functions: vec![FunctionDef {
                name: "ping".to_owned(),
                rust_path: "spikard::ping".to_owned(),
                ..FunctionDef::default()
            }],
            types: vec![TypeDef {
                name: type_name.to_owned(),
                rust_path: format!("spikard::{type_name}"),
                is_opaque: true,
                methods: vec![MethodDef {
                    name: "touch".to_owned(),
                    receiver: Some(ReceiverKind::Ref),
                    ..MethodDef::default()
                }],
                ..TypeDef::default()
            }],
            ..ApiSurface::default()
        };
        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        try_get_backend(Language::Jni)
            .unwrap()
            .generate_bindings(&api, &config)
            .unwrap()
    }

    #[test]
    fn guarded_exports_without_handles_pass() {
        let content = format!(
            "{GUARD}{}{}",
            export("a", "run_or_throw(env, f)"),
            export("b", "run_or_throw(env, f)")
        );
        check_exports(&[library(&content)]).unwrap();
    }

    #[test]
    fn an_export_on_a_handle_is_an_error() {
        for call in [
            "Box::from_raw(handle as jlong)",
            "Box::into_raw(Box::new(value)) as jlong",
            "&mut *(handle as *mut App)",
            "(*(handle as *const App)).clone()",
            "value.into_raw() as jlong",
        ] {
            let content = format!("{GUARD}{}", export("a", &format!("run_or_throw(env, || {call})")));
            let error = check_exports(&[library(&content)]).unwrap_err();
            assert!(
                error
                    .to_string()
                    .starts_with("crates/spikard-jni/src/lib.rs: alef exports"),
                "{call}: {error}"
            );
        }
    }

    #[test]
    fn an_export_without_a_panic_guard_is_an_error() {
        let content = format!(
            "{GUARD}{}{}{}",
            export("a", "run_or_throw(env, f)"),
            export("b", "f(env)"),
            export("c", "run_or_throw(env, f)")
        );
        let error = check_exports(&[library(&content)]).unwrap_err();
        assert_eq!(
            error.to_string(),
            "crates/spikard-jni/src/lib.rs: the export Java_b has no panic guard"
        );
    }

    #[test]
    fn a_guard_that_catches_nothing_is_an_error() {
        let content = format!("fn run_or_throw() {{}}\n{}", export("a", "run_or_throw(env, f)"));
        let error = check_exports(&[library(&content)]).unwrap_err();
        assert!(error.to_string().ends_with("does not call catch_unwind"));
    }

    #[test]
    fn output_without_an_export_is_an_error() {
        for files in [vec![], vec![library(GUARD)]] {
            let error = check_exports(&files).unwrap_err();
            assert!(error.to_string().starts_with("alef rendered no JNI export"));
        }
    }

    /// `App` is an excluded type in `alef.toml` and `Connection` is not, so only the second one gets
    /// exports that use a handle.
    #[test]
    fn the_check_recognizes_the_exports_that_alef_renders() {
        check_exports(&rendered("App")).unwrap();
        let error = check_exports(&rendered("Connection")).unwrap_err();
        assert!(error.to_string().contains("on a native handle"), "{error}");
    }

    #[test]
    fn the_committed_exports_are_guarded_and_use_no_handle() {
        check_exports(&[library(LIBRARY)]).unwrap();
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
