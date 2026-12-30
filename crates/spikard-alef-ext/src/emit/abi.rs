//! The version of the C ABI: the export and the header macros, and the check in each binding that
//! loads the library.
//!
//! Go, Java, C# and Zig declare the C functions from their own copy of the ABI. A library with another
//! ABI resolves the same names, so a call with an old signature would read garbage.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use anyhow::Result;
use std::path::{Path, PathBuf};

/// The version of the C ABI.
///
/// Raise it in the same change that removes an export, or changes a signature, a struct layout, an error
/// code or an ownership rule. A new export or a new error code does not change it. The rule for users is
/// in `docs/concepts/versioning.md`.
pub const ABI_VERSION: u32 = 1;

const LIB: &str = "crates/spikard-ffi/src/lib.rs";
const BUILD: &str = "crates/spikard-ffi/build.rs";
const JAVA: &str = "packages/java/src/main/java/dev/spikard/NativeLib.java";
const CSHARP: &str = "packages/csharp/src/Spikard/AbiVersion.cs";
const GO: &str = "packages/go/abi.go";
const ZIG: &str = "packages/zig/src/spikard.zig";

/// The start of the function in front of which the export is added.
const VERSION_FUNCTION: &str = "/// Return the library version string. The pointer is static and must NOT be freed.\n";

/// The export. It takes no pointer and cannot panic, so it needs neither `unsafe` nor the panic guard.
const EXPORT: &str = "\
/// Return the version of the C ABI of this library.
///
/// Compare it with `SPIKARD_ABI_VERSION` of the header before any other call. A library with another
/// version can have other signatures under the same names.
#[unsafe(no_mangle)]
pub extern \"C\" fn spikard_abi_version() -> u32 {
    @VERSION@
}

";

const BUILD_STAMP: &str = "    stamp_enabled_features(&mut header);\n";
const BUILD_STAMP_WITH_VERSIONS: &str = "    stamp_enabled_features(&mut header);\n    stamp_versions(&mut header)?;\n";
const BUILD_PUBLISH: &str = "fn publish_headers(";

const BUILD_VERSIONS: &str = r##"fn stamp_versions(header: &mut String) -> Result<(), Box<dyn std::error::Error>> {
    let anchor = "#define SPIKARD_H\n";
    let at = header.find(anchor).ok_or("the C header has no include guard")? + anchor.len();
    let mut macros = String::from(
        "\n/* The version of this C ABI. Compare it with spikard_abi_version() before any other call. */\n\
         #define SPIKARD_ABI_VERSION @VERSION@\n\n/* The release that this header belongs to. */\n",
    );
    for part in ["MAJOR", "MINOR", "PATCH"] {
        let value = std::env::var(format!("CARGO_PKG_VERSION_{part}"))?;
        macros.push_str(&format!("#define SPIKARD_VERSION_{part} {value}\n"));
    }
    let version = std::env::var("CARGO_PKG_VERSION")?;
    macros.push_str(&format!("#define SPIKARD_VERSION \"{version}\"\n"));
    header.insert_str(at, &macros);
    Ok(())
}

"##;

const JAVA_SYMBOL_CHECK: &str = "            validateRequiredSymbols(loadedLibraryPath);\n";
const JAVA_CHECKS: &str =
    "            validateAbiVersion(loadedLibraryPath);\n            validateRequiredSymbols(loadedLibraryPath);\n";
const JAVA_VALIDATOR: &str = "    private static void validateRequiredSymbols(Path loadedLibraryPath) {\n";

const JAVA_ABI_VALIDATOR: &str = r#"    // The version of the C ABI that this binding calls. A library with another ABI has the same names, so
    // the symbol check below cannot find the difference.
    private static final int ABI_VERSION = @VERSION@;

    private static void validateAbiVersion(Path loadedLibraryPath) {
        MemorySegment symbol = LIB.find("spikard_abi_version")
                .or(() -> LIB.find("_spikard_abi_version"))
                .orElse(null);
        String found = "no ABI version";
        if (symbol != null) {
            int version;
            try {
                version = (int) LINKER.downcallHandle(symbol, FunctionDescriptor.of(ValueLayout.JAVA_INT)).invokeExact();
            } catch (Throwable e) {
                throw new IllegalStateException("spikard_abi_version failed", e);
            }
            if (version == ABI_VERSION) {
                return;
            }
            found = "ABI version " + Integer.toUnsignedString(version);
        }
        throw new UnsatisfiedLinkError(
                "The native library has " + found + ", but this binding needs ABI version " + ABI_VERSION
                        + "; install the library and the binding of one release. Loaded from: "
                        + (loadedLibraryPath == null ? "java.library.path" : loadedLibraryPath));
    }

"#;

const ZIG_IMPORT: &str = "pub const c = @import(\"c\");\n";

/// Zig runs no code when it loads a library, so the application calls this once.
const ZIG_CHECK: &str = r#"
/// Fail when the loaded library has another C ABI than the header this binding was compiled with.
/// Call it before any other function: a call into a library with another ABI is undefined behaviour.
pub fn checkAbiVersion() error{AbiVersionMismatch}!void {
    try compareAbiVersion(c.spikard_abi_version());
}

/// The comparison behind `checkAbiVersion`, for the version `library`.
pub fn compareAbiVersion(library: u32) error{AbiVersionMismatch}!void {
    const binding: u32 = c.SPIKARD_ABI_VERSION;
    if (library == binding) return;
    std.log.warn("the native library has ABI version {d}, but this binding needs ABI version {d}; " ++
        "install the library and the binding of one release", .{ library, binding });
    return error.AbiVersionMismatch;
}
"#;

fn versioned(template: &str) -> String {
    template.replace("@VERSION@", &ABI_VERSION.to_string())
}

fn generated(path: &str, content: String) -> GeneratedFile {
    GeneratedFile {
        path: PathBuf::from(path),
        content,
        generated_header: true,
    }
}

/// Add the ABI version, or the check of it, to the files of `language`.
///
/// Changes nothing for a language that does not load the C ABI.
///
/// # Errors
///
/// Returns an error if alef output has a form a rewrite does not recognize.
pub fn transform(language: Language, files: &mut Vec<GeneratedFile>) -> Result<()> {
    match language {
        Language::Ffi => {
            let export = versioned(EXPORT) + VERSION_FUNCTION;
            replace_exactly(files, Path::new(LIB), VERSION_FUNCTION, &export, 1)?;
            replace_exactly(files, Path::new(BUILD), BUILD_STAMP, BUILD_STAMP_WITH_VERSIONS, 1)?;
            let stamp = versioned(BUILD_VERSIONS) + BUILD_PUBLISH;
            replace_exactly(files, Path::new(BUILD), BUILD_PUBLISH, &stamp, 1)
        }
        Language::Java => {
            replace_exactly(files, Path::new(JAVA), JAVA_SYMBOL_CHECK, JAVA_CHECKS, 1)?;
            let validator = versioned(JAVA_ABI_VALIDATOR) + JAVA_VALIDATOR;
            replace_exactly(files, Path::new(JAVA), JAVA_VALIDATOR, &validator, 1)
        }
        Language::Csharp => {
            let source = versioned(include_str!("../templates/csharp/AbiVersion.cs.jinja"));
            files.push(generated(CSHARP, source));
            Ok(())
        }
        Language::Go => {
            files.push(generated(GO, include_str!("../templates/go/abi.go.jinja").to_owned()));
            Ok(())
        }
        Language::Zig => {
            let check = format!("{ZIG_IMPORT}{ZIG_CHECK}");
            replace_exactly(files, Path::new(ZIG), ZIG_IMPORT, &check, 1)
        }
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::{ABI_VERSION, BUILD, CSHARP, GO, JAVA, LIB, ZIG, transform};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::{Path, PathBuf};

    /// The committed output of alef, so an alef template that changes also fails here.
    const COMMITTED: [(Language, &str, &str); 4] = [
        (Language::Ffi, LIB, include_str!("../../../spikard-ffi/src/lib.rs")),
        (Language::Ffi, BUILD, include_str!("../../../spikard-ffi/build.rs")),
        (
            Language::Java,
            JAVA,
            include_str!("../../../../packages/java/src/main/java/dev/spikard/NativeLib.java"),
        ),
        (
            Language::Zig,
            ZIG,
            include_str!("../../../../packages/zig/src/spikard.zig"),
        ),
    ];

    /// Generated output before this extension changes it, cut down to the anchors.
    fn plain(language: Language) -> Vec<GeneratedFile> {
        let file = |path: &str, content: &str| GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        };
        match language {
            Language::Ffi => vec![
                file(LIB, &format!("{}fn spikard_version() {{}}\n", super::VERSION_FUNCTION)),
                file(BUILD, &format!("{}{}\n", super::BUILD_STAMP, super::BUILD_PUBLISH)),
            ],
            Language::Java => vec![file(
                JAVA,
                &format!("{}{}", super::JAVA_SYMBOL_CHECK, super::JAVA_VALIDATOR),
            )],
            Language::Zig => vec![file(ZIG, super::ZIG_IMPORT)],
            _ => Vec::new(),
        }
    }

    fn content(files: &[GeneratedFile], path: &str) -> String {
        files
            .iter()
            .find(|file| file.path == Path::new(path))
            .map(|file| file.content.clone())
            .unwrap_or_default()
    }

    #[test]
    fn the_export_and_the_macro_have_the_same_version() {
        let mut files = plain(Language::Ffi);
        transform(Language::Ffi, &mut files).unwrap();
        let library = content(&files, LIB);
        assert!(library.contains(&format!(
            "pub extern \"C\" fn spikard_abi_version() -> u32 {{\n    {ABI_VERSION}\n}}"
        )));
        assert!(library.contains("fn spikard_version()"));
        let build = content(&files, BUILD);
        assert!(build.contains(&format!("#define SPIKARD_ABI_VERSION {ABI_VERSION}\\n")));
        assert_eq!(build.matches("stamp_versions(").count(), 2);
        assert!(!build.contains("@VERSION@") && !library.contains("@VERSION@"));
    }

    #[test]
    fn each_binding_compares_the_version_before_other_calls() {
        for (language, path, expected) in [
            (
                Language::Java,
                JAVA,
                format!("private static final int ABI_VERSION = {ABI_VERSION};"),
            ),
            (
                Language::Csharp,
                CSHARP,
                format!("private const uint BindingAbiVersion = {ABI_VERSION};"),
            ),
            (Language::Go, GO, "C.SPIKARD_ABI_VERSION".to_owned()),
            (Language::Zig, ZIG, "c.SPIKARD_ABI_VERSION".to_owned()),
        ] {
            let mut files = plain(language);
            transform(language, &mut files).unwrap();
            let source = content(&files, path);
            assert!(source.contains(&expected), "{language}");
            assert!(source.contains("spikard_abi_version"), "{language}");
            assert!(source.contains("but this binding needs ABI version "), "{language}");
            assert!(!source.contains("@VERSION@"), "{language}");
        }
        let mut java = plain(Language::Java);
        transform(Language::Java, &mut java).unwrap();
        assert!(content(&java, JAVA).starts_with(super::JAVA_CHECKS));
    }

    #[test]
    fn the_anchors_are_those_of_the_committed_output() {
        for (language, path, committed) in COMMITTED {
            let anchors: &[&str] = match path {
                LIB => &[super::VERSION_FUNCTION],
                BUILD => &[super::BUILD_STAMP, super::BUILD_PUBLISH],
                JAVA => &[super::JAVA_SYMBOL_CHECK, super::JAVA_VALIDATOR],
                _ => &[super::ZIG_IMPORT],
            };
            for anchor in anchors {
                assert_eq!(committed.matches(anchor).count(), 1, "{language}: {anchor:?} in {path}");
            }
        }
    }

    #[test]
    fn a_language_without_the_c_abi_is_unchanged() {
        let mut files = Vec::new();
        transform(Language::Python, &mut files).unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn unknown_output_is_an_error() {
        for language in [Language::Ffi, Language::Java, Language::Zig] {
            assert!(transform(language, &mut Vec::new()).is_err(), "{language}");
        }
    }
}
