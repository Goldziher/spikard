//! Published package names and install instructions, one entry per language.
//!
//! The project scaffolds and `spikard features` read this table and nothing else, so the CLI cannot
//! hand out a package name that differs from the published one. The table is generated from
//! `alef.toml`, which also feeds the package READMEs.

mod table;

pub use table::{
    BINDINGS, CSHARP, DART, ELIXIR, FFI, GO, JAVA, KOTLIN, PHP, PYTHON, RUBY, RUST, SWIFT, TYPESCRIPT, WASM, ZIG,
};

use serde::Serialize;

/// Version of the packages that this CLI scaffolds and refers to.
pub const PACKAGE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Support tier of a binding for 1.0 (ADR 0026).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum SupportTier {
    Stable,
    Preview,
    Experimental,
}

impl SupportTier {
    /// Name of the tier in reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Preview => "preview",
            Self::Experimental => "experimental",
        }
    }
}

/// Where the package of one language is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PackageCoordinate {
    /// Identifier of the language, as accepted by `--lang` where the CLI generates code for it
    pub id: &'static str,
    /// Name of the language for people
    pub name: &'static str,
    /// Registry that serves the package
    pub registry: &'static str,
    /// Package name in the registry
    pub package: &'static str,
    /// Install instruction with a `{version}` placeholder
    install: &'static str,
    /// Support tier, or `None` for the Rust crate, which is the core and not a binding
    pub tier: Option<SupportTier>,
}

impl PackageCoordinate {
    /// How to install the package version that matches this CLI.
    #[must_use]
    pub fn install_instruction(&self) -> String {
        self.install.replace("{version}", PACKAGE_VERSION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;
    use std::path::Path;
    use toml::Value;

    fn alef_crate() -> Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../alef.toml");
        let text = std::fs::read_to_string(path).expect("read alef.toml");
        let config: Value = toml::from_str(&text).expect("parse alef.toml");
        config["crates"][0].clone()
    }

    #[test]
    fn table_names_the_published_packages_of_alef_toml() {
        let alef = alef_crate();
        let published = &alef["e2e"]["registry"]["packages"];
        let mut compared = 0;
        for coordinate in BINDINGS.iter().chain([&RUST]) {
            let key = if coordinate.id == "typescript" {
                "node"
            } else {
                coordinate.id
            };
            let Some(entry) = published.get(key) else {
                assert_eq!(coordinate.id, "ffi", "{} has no registry entry", coordinate.id);
                continue;
            };
            let name = entry["name"].as_str().expect("package name");
            let expected = if coordinate.id == "kotlin" {
                format!("{}:{name}", alef["kotlin"]["package"].as_str().expect("Maven group"))
            } else {
                name.to_string()
            };
            assert_eq!(
                coordinate.package, expected,
                "{} differs from alef.toml; run crates/spikard-cli/scripts/generate_coordinates.py",
                coordinate.id
            );
            compared += 1;
        }
        assert_eq!(compared, 14, "13 bindings from a registry and the Rust crate");
    }

    #[test]
    fn table_covers_every_documented_language() {
        let alef = alef_crate();
        let documented: BTreeSet<&str> = alef["readme"]["languages"]
            .as_table()
            .expect("README languages")
            .keys()
            .map(String::as_str)
            // The Android package has its own README, but it is a second package of the Kotlin binding.
            .filter(|language| *language != "kotlin_android")
            .collect();
        let covered: BTreeSet<&str> = BINDINGS.iter().chain([&RUST]).map(|entry| entry.id).collect();
        assert_eq!(covered, documented);
    }

    #[test]
    fn table_has_the_tiers_of_alef_toml() {
        let alef = alef_crate();
        let languages = &alef["readme"]["languages"];
        for coordinate in &BINDINGS {
            let expected = match languages[coordinate.id].get("tier").and_then(Value::as_integer) {
                Some(1) => SupportTier::Stable,
                Some(2) => SupportTier::Preview,
                Some(3) => SupportTier::Experimental,
                other => panic!("alef.toml has the tier {other:?} for {}", coordinate.id),
            };
            assert_eq!(
                coordinate.tier,
                Some(expected),
                "{} differs from alef.toml; run crates/spikard-cli/scripts/generate_coordinates.py",
                coordinate.id
            );
        }
        assert_eq!(RUST.tier, None);
        assert!(languages["rust"].get("tier").is_none());
    }

    #[test]
    fn install_instructions_have_no_open_placeholder() {
        for coordinate in BINDINGS.iter().chain([&RUST]) {
            let instruction = coordinate.install_instruction();
            for placeholder in ["{version}", "{package}", "{repository}"] {
                assert!(!instruction.contains(placeholder), "{instruction}");
            }
        }
        assert_eq!(
            ELIXIR.install_instruction(),
            format!("add {{:spikard, \"~> {PACKAGE_VERSION}\"}} to deps in mix.exs, then run mix deps.get")
        );
    }
}
