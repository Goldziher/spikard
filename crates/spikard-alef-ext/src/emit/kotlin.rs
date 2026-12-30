//! Kotlin emission for the HTTP extension, and a fix for alef's Android value-method mapper.
//!
//! The Kotlin/JVM package is not generated. It is a hand-written extension module that depends on the
//! Java artifact, so alef's own Kotlin/JVM output, which repeats the Java API, is dropped.

use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::{Result, ensure};
use std::path::Path;

/// Declaration of the mapper alef emits into each Android data class that has instance methods.
const VALUE_METHOD_MAPPER_DECLARATION: &str = "private val VALUE_METHOD_MAPPER =";

/// alef's initializer for that mapper: a bare Jackson mapper, which writes `ByteArray` as base64.
const BARE_MAPPER: &str =
    "private val VALUE_METHOD_MAPPER = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()\n";

/// Replacement initializer: a copy of the shared mapper, which writes `ByteArray` as the integer
/// array that alef's other backends send.
const SHARED_MAPPER: &str = "private val VALUE_METHOD_MAPPER = SpikardBridgeJson.mapper.copy()\n";

/// The source directory alef seeds with an example that belongs in no published package.
const SAMPLE: &str = "packages/kotlin/src/main/kotlin/dev/spikard/sample/Sample.kt";

/// Drop the Kotlin/JVM bindings alef generates.
///
/// Files without the `.kt` extension stay. The `App.kt` of the service stage passes through no
/// extension hook; `[workspace.ownership]` in `alef.toml` lists it instead.
pub fn drop_generated_bindings(files: &mut Vec<GeneratedFile>) {
    files.retain(|file| file.path.extension().is_none_or(|extension| extension != "kt"));
}

/// Drop the sample source file alef seeds into the Kotlin/JVM package.
pub fn drop_sample(files: &mut Vec<GeneratedFile>) {
    files.retain(|file| file.path != Path::new(SAMPLE));
}

/// Emit Kotlin HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(vec![])`.
pub fn emit(_api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    if !cfg.lifecycle_hooks.is_empty() {
        tracing::debug!(
            "lifecycle hook emission not implemented for kotlin ({} hooks)",
            cfg.lifecycle_hooks.len()
        );
    }
    Ok(vec![])
}

/// Base every generated `VALUE_METHOD_MAPPER` on the shared `SpikardBridgeJson.mapper`.
///
/// alef configures the two mappers separately and registers its `ByteArray` module only on the
/// shared one. A data class with a `ByteArray` field, such as `UploadFile`, therefore reaches Rust
/// as base64 text that nothing marks as base64.
///
/// # Errors
///
/// Returns an error if alef emits the mapper in a form this does not recognize, so that an alef
/// upgrade cannot drop the fix silently.
pub fn share_value_method_mapper(files: &mut [GeneratedFile]) -> Result<()> {
    for file in files.iter_mut() {
        if !file.content.contains(VALUE_METHOD_MAPPER_DECLARATION) || file.content.contains(SHARED_MAPPER) {
            continue;
        }
        ensure!(
            file.content.contains(BARE_MAPPER),
            "{}: alef changed how it emits VALUE_METHOD_MAPPER; check that it writes ByteArray as an \
             integer array, then update or remove share_value_method_mapper",
            file.path.display()
        );
        file.content = file.content.replace(BARE_MAPPER, SHARED_MAPPER);
    }
    Ok(())
}

/// The flattened map of `ProblemDetails` as alef declares it.
const NULLABLE_FLATTENED_MAP: &str = "\
    @param:com.fasterxml.jackson.annotation.JsonAnySetter
    val extensions: Map<String, Any>? = null,
";

/// The declaration whose default is what Jackson reads from a document without extension members.
const EMPTY_FLATTENED_MAP: &str = "\
    @param:com.fasterxml.jackson.annotation.JsonAnySetter
    val extensions: Map<String, Any> = emptyMap(),
";

/// Make the flattened map of the Kotlin Android `ProblemDetails` empty by default.
///
/// Jackson passes an empty map to a `@JsonAnySetter` parameter when the document has no other member.
/// With alef's default of `null`, a value that crossed the native library was not equal to the one that
/// was sent.
///
/// # Errors
///
/// Returns an error if alef declares the any-setter in a form this does not recognize.
pub fn default_flattened_map(files: &mut [GeneratedFile]) -> Result<()> {
    for file in files.iter_mut() {
        if !file.content.contains("JsonAnySetter\n") || file.content.contains(EMPTY_FLATTENED_MAP) {
            continue;
        }
        ensure!(
            file.content.contains(NULLABLE_FLATTENED_MAP),
            "{}: alef changed how it emits a flattened map; update or remove default_flattened_map",
            file.path.display()
        );
        file.content = file.content.replace(NULLABLE_FLATTENED_MAP, EMPTY_FLATTENED_MAP);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        EMPTY_FLATTENED_MAP, NULLABLE_FLATTENED_MAP, SAMPLE, SHARED_MAPPER, default_flattened_map,
        drop_generated_bindings, drop_sample, share_value_method_mapper,
    };
    use crate::emit::service_api::{crate_config, render_named, surface_with_app};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const PLATFORMS: &str = include_str!("../../../../platforms.toml");
    const GRADLE: &str = include_str!("../../../../packages/kotlin/build.gradle.kts");
    const WORKSPACE: &str = include_str!("../../../../Cargo.toml");

    fn file(path: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: String::new(),
            generated_header: false,
        }
    }

    fn kotlin_file(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("UploadFile.kt"),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    #[test]
    fn the_generated_bindings_and_the_sample_are_dropped() {
        let mut files = vec![
            file("packages/kotlin/src/main/kotlin/dev/spikard/Spikard.kt"),
            file("packages/kotlin/LICENSE"),
        ];
        drop_generated_bindings(&mut files);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, Path::new("packages/kotlin/LICENSE"));

        let mut files = vec![file(SAMPLE), file("packages/kotlin/build.gradle.kts")];
        drop_sample(&mut files);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, Path::new("packages/kotlin/build.gradle.kts"));
    }

    #[test]
    fn alef_syncs_the_version_of_the_kotlin_package() {
        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        assert_eq!(config.package_dir(Language::Kotlin), "packages/kotlin");

        let version = WORKSPACE.lines().find(|line| line.starts_with("version = ")).unwrap();
        assert!(
            GRADLE.lines().any(|line| line == version),
            "build.gradle.kts must state {version}"
        );
    }

    #[test]
    fn the_service_wrapper_alef_writes_is_owned_by_the_user() {
        let config = crate_config(ALEF_TOML, "spikard").unwrap();
        let wrapper = render_named(&surface_with_app(), Language::Kotlin, &config, "App.kt").unwrap();

        let raw: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let owned = raw["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        assert!(owned.iter().any(|path| path.as_str() == wrapper.path.to_str()));
    }

    #[test]
    fn every_document_states_the_published_coordinate() {
        const COORDINATE: &str = "dev.spikard:spikard-kotlin";
        assert!(GRADLE.contains("groupId = \"dev.spikard\"") && GRADLE.contains("artifactId = \"spikard-kotlin\""));

        let raw: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let crates = raw["crates"].as_array().unwrap();
        let readme = &crates[0]["readme"]["languages"]["kotlin"];
        assert_eq!(readme["package_name"].as_str(), Some(COORDINATE));
        assert_eq!(
            crates[0]["e2e"]["registry"]["packages"]["kotlin"]["name"].as_str(),
            Some("spikard-kotlin")
        );
        let platforms: toml::Value = toml::from_str(PLATFORMS).unwrap();
        assert_eq!(
            platforms["registries"]["maven-kotlin"]["packages"][0].as_str(),
            Some(COORDINATE)
        );
        for (name, text) in [
            (
                "docs/getting-started/installation.md",
                include_str!("../../../../docs/getting-started/installation.md"),
            ),
            (
                "templates/readme/root.md",
                include_str!("../../../../templates/readme/root.md"),
            ),
        ] {
            assert!(
                text.contains("{{ package.kotlin }}"),
                "{name} must take the coordinate from platforms.toml"
            );
        }
    }

    #[test]
    fn value_method_mapper_is_based_on_the_shared_mapper() {
        let mut files = [
            kotlin_file(
                "private val VALUE_METHOD_MAPPER = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()\n    \
                 .registerModule(m)\n",
            ),
            kotlin_file("data class Plain(val a: Int)\n"),
        ];

        share_value_method_mapper(&mut files).unwrap();
        share_value_method_mapper(&mut files).unwrap();

        assert_eq!(files[0].content, format!("{SHARED_MAPPER}    .registerModule(m)\n"));
        assert_eq!(files[1].content, "data class Plain(val a: Int)\n");
    }

    #[test]
    fn a_flattened_map_is_empty_by_default() {
        let mut files = [
            kotlin_file(NULLABLE_FLATTENED_MAP),
            kotlin_file("data class Plain(val a: Map<String, Any>? = null)\n"),
        ];

        default_flattened_map(&mut files).unwrap();
        default_flattened_map(&mut files).unwrap();

        assert_eq!(files[0].content, EMPTY_FLATTENED_MAP);
        assert_eq!(files[1].content, "data class Plain(val a: Map<String, Any>? = null)\n");
    }

    #[test]
    fn an_unrecognized_flattened_map_is_an_error() {
        let mut files = [kotlin_file(
            "@param:JsonAnySetter\n    val extra: Map<String, Any?>? = null,\n",
        )];
        assert!(default_flattened_map(&mut files).is_err());
    }

    #[test]
    fn unrecognized_value_method_mapper_is_an_error() {
        let mut files = [kotlin_file("private val VALUE_METHOD_MAPPER = somethingElse()\n")];
        assert!(share_value_method_mapper(&mut files).is_err());
    }
}
