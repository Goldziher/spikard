//! Tier statements in the package manifests of the Tier 3 bindings (ADR 0026).
//!
//! alef has one `[crates.scaffold] description` for every registry. This module replaces it in the
//! manifests of the experimental packages. SwiftPM and Zig manifests have no description field, so
//! they get a comment.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use anyhow::Result;
use std::path::Path;

/// `[crates.scaffold] description` in `alef.toml`, which alef writes into every manifest.
const SHARED_DESCRIPTION: &str = "Codegen-first polyglot web toolkit with a Rust core and bindings for 14 languages";

const WASM_DESCRIPTION: &str =
    "Spikard for WebAssembly (experimental), with types, validation and configuration but no server";
const DART_DESCRIPTION: &str =
    "Spikard for Dart (experimental), bindings for a codegen-first web toolkit with a Rust core";
const ANDROID_DESCRIPTION: &str =
    "Spikard for Android (experimental), with types, validation and configuration but no server";

const ANDROID_BUILD_FILE: &str = "build.gradle.kts";

const SWIFT_IMPORT: &str = "import PackageDescription\n";
const SWIFT_NOTICE: &str =
    "// Spikard for Swift is experimental (Tier 3, ADR 0026): any release may break it.\nimport PackageDescription\n";

const ZIG_NAME: &str = "    .name = .spikard,\n";
const ZIG_NOTICE: &str =
    "    // Spikard for Zig is experimental (Tier 3, ADR 0026): any release may break it.\n    .name = .spikard,\n";

/// State the tier in the scaffolded manifests of a Tier 3 language.
///
/// Does nothing for another language, or for a manifest that `files` does not hold.
///
/// # Errors
///
/// Returns an error if a manifest does not hold the text to replace exactly once.
pub fn state_in_scaffold(files: &mut [GeneratedFile], language: Language) -> Result<()> {
    match language {
        Language::Wasm => replace_if_present(
            files,
            "crates/spikard-wasm/package.json",
            &format!("\"description\": \"{SHARED_DESCRIPTION}\""),
            &format!("\"description\": \"{WASM_DESCRIPTION}\""),
        ),
        Language::Dart => replace_if_present(
            files,
            "packages/dart/pubspec.yaml",
            &format!("description: {SHARED_DESCRIPTION}\n"),
            &format!("description: {DART_DESCRIPTION}\n"),
        ),
        Language::Swift => {
            replace_if_present(files, "Package.swift", SWIFT_IMPORT, SWIFT_NOTICE)?;
            replace_if_present(files, "packages/swift/Package.swift", SWIFT_IMPORT, SWIFT_NOTICE)
        }
        Language::Zig => replace_if_present(files, "packages/zig/build.zig.zon", ZIG_NAME, ZIG_NOTICE),
        _ => Ok(()),
    }
}

/// State the tier in the POM description of the Android library.
///
/// alef emits this build file with the bindings, not with the scaffold, and its directory follows the
/// Gradle layout. The file is therefore found by name.
///
/// # Errors
///
/// Returns an error if the build file does not hold the shared description exactly once.
pub fn state_in_android_build(files: &mut [GeneratedFile]) -> Result<()> {
    let build_file = files
        .iter()
        .find(|file| {
            file.path.file_name().is_some_and(|name| name == ANDROID_BUILD_FILE) && file.content.contains("pom {")
        })
        .map(|file| file.path.clone());
    match build_file {
        Some(path) => replace_exactly(files, &path, SHARED_DESCRIPTION, ANDROID_DESCRIPTION, 1),
        None => Ok(()),
    }
}

fn replace_if_present(files: &mut [GeneratedFile], path: &str, old: &str, new: &str) -> Result<()> {
    let path = Path::new(path);
    if files.iter().any(|file| file.path == path) {
        replace_exactly(files, path, old, new, 1)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        ANDROID_DESCRIPTION, DART_DESCRIPTION, SHARED_DESCRIPTION, WASM_DESCRIPTION, state_in_android_build,
        state_in_scaffold,
    };
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use minijinja::{Environment, Value};
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const TEMPLATES: &[(&str, &str)] = &[
        (
            "language_package.md",
            include_str!("../../../../templates/readme/language_package.md"),
        ),
        ("python.md", include_str!("../../../../templates/readme/python.md")),
        ("go.md", include_str!("../../../../templates/readme/go.md")),
        ("kotlin.md", include_str!("../../../../templates/readme/kotlin.md")),
        (
            "kotlin_android.md",
            include_str!("../../../../templates/readme/kotlin_android.md"),
        ),
        (
            "partials/facts.md.jinja",
            include_str!("../../../../templates/readme/partials/facts.md.jinja"),
        ),
        (
            "partials/tier.md.jinja",
            include_str!("../../../../templates/readme/partials/tier.md.jinja"),
        ),
        (
            "partials/badges.html.jinja",
            include_str!("../../../../templates/readme/partials/badges.html.jinja"),
        ),
        (
            "partials/installation.md.jinja",
            include_str!("../../../../templates/readme/partials/installation.md.jinja"),
        ),
    ];
    /// The assignment of ADR 0026.
    const TIERS: &[(i64, &str, &[&str])] = &[
        (1, "Binding tier 1.", &["python", "typescript", "ruby"]),
        (
            2,
            "Binding tier 2: preview.",
            &["php", "elixir", "ffi", "go", "java", "csharp", "kotlin"],
        ),
        (
            3,
            "Binding tier 3: experimental.",
            &["swift", "dart", "zig", "wasm", "kotlin_android"],
        ),
    ];
    const TIER_DEFINITIONS: &str = "https://goldziher.github.io/spikard/concepts/versioning/";
    /// Lines of a README that a reader sees first, and the lines alef's own header takes of them.
    const FIRST_SCREEN: usize = 20;
    const ALEF_HEADER: usize = 5;

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    fn crate_config() -> toml::Table {
        let config: toml::Table = ALEF_TOML.parse().unwrap();
        config["crates"][0].as_table().unwrap().clone()
    }

    fn readme_config(language: &str) -> toml::Table {
        crate_config()["readme"]["languages"][language]
            .as_table()
            .unwrap()
            .clone()
    }

    fn render(language: &str) -> String {
        let mut config = readme_config(language);
        for (key, value) in [
            ("language", language),
            ("version", "1.2.3"),
            ("license", "MIT"),
            ("repository", "https://github.com/Goldziher/spikard"),
        ] {
            config.insert(key.to_owned(), toml::Value::String(value.to_owned()));
        }
        let mut env = Environment::new();
        alef::template::configure_env(&mut env);
        for (name, source) in TEMPLATES {
            env.add_template(name, source).unwrap();
        }
        env.add_filter("include_snippet", |_: Value, language: String| {
            format!("snippet for {language}")
        });
        let template = config["template"].as_str().unwrap().to_owned();
        env.get_template(&template)
            .unwrap()
            .render(alef::template::to_value(&config))
            .unwrap()
    }

    #[test]
    fn every_binding_readme_states_its_tier_in_the_first_screen() {
        let mut assigned = 0;
        for (tier, statement, languages) in TIERS {
            for language in *languages {
                assert_eq!(
                    readme_config(language)["tier"].as_integer(),
                    Some(*tier),
                    "tier of {language}"
                );
                let readme = render(language);
                let first_screen = readme
                    .lines()
                    .take(FIRST_SCREEN - ALEF_HEADER)
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(
                    first_screen.contains(statement),
                    "{language} does not state `{statement}`:\n{first_screen}"
                );
                assert!(
                    first_screen.contains(TIER_DEFINITIONS),
                    "{language} does not link the tiers:\n{first_screen}"
                );
                assigned += 1;
            }
        }
        let configured = crate_config()["readme"]["languages"].as_table().unwrap().len();
        assert_eq!(
            assigned + 1,
            configured,
            "every README but the one of the Rust core has a tier"
        );
    }

    #[test]
    fn a_tier_3_readme_claims_no_maturity() {
        for language in TIERS[2].2 {
            let readme = render(language).to_lowercase();
            for word in ["stable", "production", "lifecycle hooks", "websocket"] {
                assert!(!readme.contains(word), "the {language} README contains `{word}`");
            }
        }
    }

    #[test]
    fn a_package_without_a_server_presents_no_server_api() {
        for (language, statement) in [("wasm", "not a server"), ("kotlin_android", "**no server**")] {
            let readme = render(language);
            assert!(readme.contains(statement), "{language}");
            for text in ["routing", "Middleware", "Request extraction"] {
                assert!(!readme.contains(text), "the {language} README contains `{text}`");
            }
        }
    }

    /// `spikard generate` writes these languages. Python, Go and the two Kotlin packages have their own templates.
    #[test]
    fn only_an_output_language_of_the_generator_advertises_codegen() {
        const GENERATED: &[&str] = &["typescript", "ruby", "php", "elixir", "rust"];
        const CLAIMS: &[&str] = &["Spec-driven codegen", "Spec support"];

        let languages = crate_config()["readme"]["languages"].as_table().unwrap().clone();
        let mut rendered = 0;
        for (language, config) in &languages {
            if config["template"].as_str() != Some("language_package.md") {
                continue;
            }
            let readme = render(language);
            for claim in CLAIMS {
                assert_eq!(
                    readme.contains(claim),
                    GENERATED.contains(&language.as_str()),
                    "{language}: `{claim}`"
                );
            }
            rendered += 1;
        }
        assert_eq!(
            rendered,
            languages.len() - 4,
            "all but Python, Go, Kotlin and Kotlin-Android share the template"
        );
    }

    #[test]
    fn a_tier_3_server_readme_describes_the_request_of_its_handlers() {
        for language in ["swift", "dart", "zig"] {
            let readme = render(language);
            assert_eq!(readme.matches("| **Request data** |").count(), 1, "{language}");
            assert!(!readme.contains("Typed structs"), "{language}");
        }
    }

    #[test]
    fn the_shared_description_is_the_configured_one() {
        assert_eq!(
            crate_config()["scaffold"]["description"].as_str(),
            Some(SHARED_DESCRIPTION)
        );
    }

    #[test]
    fn tier_3_manifests_say_experimental() {
        let cases = [
            (
                Language::Wasm,
                file(
                    "crates/spikard-wasm/package.json",
                    &format!("  \"description\": \"{SHARED_DESCRIPTION}\",\n"),
                ),
                format!("  \"description\": \"{WASM_DESCRIPTION}\",\n"),
            ),
            (
                Language::Dart,
                file(
                    "packages/dart/pubspec.yaml",
                    &format!("name: spikard\ndescription: {SHARED_DESCRIPTION}\n"),
                ),
                format!("name: spikard\ndescription: {DART_DESCRIPTION}\n"),
            ),
            (
                Language::Swift,
                file(
                    "Package.swift",
                    "// swift-tools-version: 6.2\nimport PackageDescription\n",
                ),
                "// swift-tools-version: 6.2\n\
                 // Spikard for Swift is experimental (Tier 3, ADR 0026): any release may break it.\n\
                 import PackageDescription\n"
                    .to_owned(),
            ),
            (
                Language::Zig,
                file("packages/zig/build.zig.zon", ".{\n    .name = .spikard,\n}\n"),
                ".{\n    // Spikard for Zig is experimental (Tier 3, ADR 0026): any release may break it.\n    \
                 .name = .spikard,\n}\n"
                    .to_owned(),
            ),
        ];
        for (language, manifest, expected) in cases {
            let mut files = [manifest];
            state_in_scaffold(&mut files, language).unwrap();
            assert_eq!(files[0].content, expected);
            assert!(files[0].content.contains("experimental"));
        }
    }

    #[test]
    fn other_languages_keep_the_shared_description() {
        let content = format!("\"description\": \"{SHARED_DESCRIPTION}\"");
        let mut files = [file("crates/spikard-wasm/package.json", &content)];
        state_in_scaffold(&mut files, Language::Node).unwrap();
        assert_eq!(files[0].content, content);
    }

    #[test]
    fn a_manifest_without_the_expected_text_is_an_error() {
        let mut files = [file("packages/dart/pubspec.yaml", "name: spikard\n")];
        let error = state_in_scaffold(&mut files, Language::Dart).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("packages/dart/pubspec.yaml: expected 1 occurrences")
        );
    }

    #[test]
    fn the_android_pom_says_experimental() {
        let build = format!("pom {{\n    description.set(\"{SHARED_DESCRIPTION}\")\n}}\n");
        let mut files = [
            file("packages/kotlin-android/settings.gradle.kts", ""),
            file("packages/kotlin-android/build.gradle.kts", &build),
        ];
        state_in_android_build(&mut files).unwrap();
        assert_eq!(
            files[1].content,
            format!("pom {{\n    description.set(\"{ANDROID_DESCRIPTION}\")\n}}\n")
        );
        assert!(ANDROID_DESCRIPTION.contains("experimental"));
    }
}
