//! Visibility of the FFI class in the Java package.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::Result;
use std::path::Path;

/// The class that calls the C library. `Spikard` delegates every function to it.
const FFI_CLASS_FILE: &str = "packages/java/src/main/java/dev/spikard/SpikardRs.java";

const PUBLIC_DECLARATION: &str = "public final class SpikardRs {";

const PACKAGE_PRIVATE_DECLARATION: &str = "final class SpikardRs {";

/// Make the FFI class package-private.
///
/// alef declares it public beside the public `Spikard` facade, so the package offers every top-level
/// function twice. Only classes in the same package use it.
///
/// # Errors
///
/// Returns an error if alef does not emit the class, or declares it in another form.
pub fn hide_ffi_class(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(
        files,
        Path::new(FFI_CLASS_FILE),
        PUBLIC_DECLARATION,
        PACKAGE_PRIVATE_DECLARATION,
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::{FFI_CLASS_FILE, hide_ffi_class};
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    const FACADE_FILE: &str = "packages/java/src/main/java/dev/spikard/Spikard.java";
    const FACADE: &str = "public final class Spikard {\n    private Spikard() { }\n}\n";

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn only_the_facade_stays_public() {
        let mut files = [
            file(
                FFI_CLASS_FILE,
                "@SuppressWarnings(\"PMD\")\npublic final class SpikardRs {\n    private SpikardRs() { }\n}\n",
            ),
            file(FACADE_FILE, FACADE),
        ];

        hide_ffi_class(&mut files).unwrap();

        assert_eq!(
            files[0].content,
            "@SuppressWarnings(\"PMD\")\nfinal class SpikardRs {\n    private SpikardRs() { }\n}\n"
        );
        assert_eq!(files[1].content, FACADE);
    }

    #[test]
    fn an_unknown_declaration_is_an_error() {
        let mut files = [file(FFI_CLASS_FILE, "public class SpikardRs {\n}\n")];
        assert!(hide_ffi_class(&mut files).is_err());
        assert_eq!(files[0].content, "public class SpikardRs {\n}\n");
    }
}
