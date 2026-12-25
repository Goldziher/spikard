//! Kotlin emission for the HTTP extension, and a fix for alef's Android value-method mapper.

use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::{Result, ensure};

/// Declaration of the mapper alef emits into each Android data class that has instance methods.
const VALUE_METHOD_MAPPER_DECLARATION: &str = "private val VALUE_METHOD_MAPPER =";

/// alef's initializer for that mapper: a bare Jackson mapper, which writes `ByteArray` as base64.
const BARE_MAPPER: &str =
    "private val VALUE_METHOD_MAPPER = com.fasterxml.jackson.module.kotlin.jacksonObjectMapper()\n";

/// Replacement initializer: a copy of the shared mapper, which writes `ByteArray` as the integer
/// array that alef's other backends send.
const SHARED_MAPPER: &str = "private val VALUE_METHOD_MAPPER = SpikardBridgeJson.mapper.copy()\n";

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

#[cfg(test)]
mod tests {
    use super::{SHARED_MAPPER, share_value_method_mapper};
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    fn kotlin_file(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("UploadFile.kt"),
            content: content.to_owned(),
            generated_header: false,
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
    fn unrecognized_value_method_mapper_is_an_error() {
        let mut files = [kotlin_file("private val VALUE_METHOD_MAPPER = somethingElse()\n")];
        assert!(share_value_method_mapper(&mut files).is_err());
    }
}
