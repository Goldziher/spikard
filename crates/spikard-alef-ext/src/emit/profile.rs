//! The release profile of the native crates that the Cargo workspace does not hold.
//!
//! Cargo reads profiles from the workspace root only, and each of these crates is its own root. alef has
//! no setting for a profile, so this module appends a copy of `[profile.release]` of the root
//! `Cargo.toml` to their manifests. `scripts/tests/test_release_profile.py` compares the committed copies.

use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use anyhow::{Context as _, Result, ensure};
use std::path::Path;

/// Read at compile time, so that a changed profile rebuilds the generator.
const WORKSPACE_MANIFEST: &str = include_str!("../../../../Cargo.toml");

const HEADER: &str = "[profile.release]";

const NOTICE: &str = "# A copy of the root Cargo.toml: Cargo does not read its profiles for this crate.";

/// Append the release profile of the workspace to the manifest of the native crate of `language`.
///
/// Does nothing for another language, or for a manifest that `files` does not hold.
///
/// # Errors
///
/// Returns an error if the root `Cargo.toml` has no release profile, or if alef writes a profile
/// into the manifest itself.
pub fn copy_release_profile(files: &mut [GeneratedFile], language: Language) -> Result<()> {
    let manifest = match language {
        Language::Ruby => "packages/ruby/ext/spikard_rb/native/Cargo.toml",
        Language::Php => "crates/spikard-php/Cargo.toml",
        Language::Elixir => "packages/elixir/native/spikard_nif/Cargo.toml",
        Language::Dart => "packages/dart/rust/Cargo.toml",
        _ => return Ok(()),
    };
    let Some(file) = files.iter_mut().find(|file| file.path == Path::new(manifest)) else {
        return Ok(());
    };
    ensure!(
        !file.content.contains("[profile."),
        "{manifest}: alef writes a profile; check whether the copy is still needed"
    );
    let profile = release_profile(WORKSPACE_MANIFEST)?;
    file.content = format!("{}\n\n{NOTICE}\n{profile}", file.content.trim_end());
    Ok(())
}

/// The `[profile.release]` table of `manifest`, without comments and blank lines.
fn release_profile(manifest: &str) -> Result<String> {
    let mut lines = manifest.lines().skip_while(|line| *line != HEADER);
    let header = lines
        .next()
        .with_context(|| format!("the root Cargo.toml has no {HEADER}"))?;
    let settings = lines
        .take_while(|line| !line.starts_with('['))
        .filter(|line| !line.is_empty() && !line.starts_with('#'));
    Ok(std::iter::once(header)
        .chain(settings)
        .flat_map(|line| [line, "\n"])
        .collect())
}

#[cfg(test)]
mod tests {
    use super::{NOTICE, WORKSPACE_MANIFEST, copy_release_profile, release_profile};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::PathBuf;

    const RUBY: &str = "packages/ruby/ext/spikard_rb/native/Cargo.toml";

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn the_profile_ends_at_the_next_table_and_keeps_no_comment() {
        let manifest = "[profile.release]\nlto = \"fat\"\n\n# dev\n[profile.dev]\ndebug = true\n";
        assert_eq!(release_profile(manifest).unwrap(), "[profile.release]\nlto = \"fat\"\n");
        assert!(release_profile("[profile.dev]\n").is_err());
    }

    #[test]
    fn each_excluded_native_crate_gets_the_profile_of_the_workspace() {
        let profile = release_profile(WORKSPACE_MANIFEST).unwrap();
        for (language, path) in [
            (Language::Ruby, RUBY),
            (Language::Php, "crates/spikard-php/Cargo.toml"),
            (Language::Elixir, "packages/elixir/native/spikard_nif/Cargo.toml"),
            (Language::Dart, "packages/dart/rust/Cargo.toml"),
        ] {
            let mut files = vec![file(path, "[package]\n")];
            copy_release_profile(&mut files, language).unwrap();
            assert_eq!(files[0].content, format!("[package]\n\n{NOTICE}\n{profile}"), "{path}");
        }
    }

    #[test]
    fn other_files_and_languages_are_left_unchanged() {
        let mut files = vec![file(RUBY, "[package]\n")];
        copy_release_profile(&mut files, Language::Python).unwrap();
        copy_release_profile(&mut files, Language::Php).unwrap();
        assert_eq!(files[0].content, "[package]\n");
    }

    #[test]
    fn a_profile_from_alef_is_an_error() {
        let mut files = vec![file(RUBY, "[profile.release]\n")];
        assert!(copy_release_profile(&mut files, Language::Ruby).is_err());
    }
}
