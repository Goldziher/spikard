//! Exact text rewrites of alef output.

use alef::core::backend::GeneratedFile;
use anyhow::{Context as _, Result, ensure};
use std::path::Path;

/// Replace every occurrence of `old` with `new` in the one file at `path`.
///
/// The match runs on the text alef hands to the extension hooks. That text is not formatted yet, so
/// it can differ from the committed file.
///
/// # Errors
///
/// Returns an error, and changes nothing, unless exactly one file has this path and `old` occurs in
/// it exactly `count` times. A template change in alef therefore stops generation instead of
/// dropping the rewrite.
pub fn replace_exactly(files: &mut [GeneratedFile], path: &Path, old: &str, new: &str, count: usize) -> Result<()> {
    ensure!(!old.is_empty(), "{}: the text to replace is empty", path.display());
    let mut candidates = files.iter_mut().filter(|file| file.path == path);
    let file = candidates
        .next()
        .with_context(|| format!("{}: not among the generated files", path.display()))?;
    ensure!(
        candidates.next().is_none(),
        "{}: generated more than once",
        path.display()
    );
    let found = file.content.matches(old).count();
    ensure!(
        found == count,
        "{}: expected {count} occurrences of {old:?}, found {found}; check whether an alef template changed",
        path.display()
    );
    file.content = file.content.replace(old, new);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::replace_exactly;
    use alef::core::backend::GeneratedFile;
    use std::path::{Path, PathBuf};

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn replaces_every_occurrence_in_the_named_file_only() {
        let mut files = vec![file("a/service.rs", "one two one"), file("b/service.rs", "one")];
        replace_exactly(&mut files, Path::new("a/service.rs"), "one", "1", 2).unwrap();
        assert_eq!(files[0].content, "1 two 1");
        assert_eq!(files[1].content, "one");
    }

    #[test]
    fn a_different_count_is_an_error_and_changes_nothing() {
        for (count, found) in [(0, 2), (1, 2), (3, 2)] {
            let mut files = vec![file("service.rs", "one two one")];
            let error = replace_exactly(&mut files, Path::new("service.rs"), "one", "1", count).unwrap_err();
            assert_eq!(
                error.to_string(),
                format!(
                    "service.rs: expected {count} occurrences of \"one\", found {found}; \
                     check whether an alef template changed"
                )
            );
            assert_eq!(files[0].content, "one two one");
        }
    }

    #[test]
    fn a_missing_file_is_an_error() {
        let mut files = vec![file("lib.rs", "one")];
        let error = replace_exactly(&mut files, Path::new("service.rs"), "one", "1", 1).unwrap_err();
        assert_eq!(error.to_string(), "service.rs: not among the generated files");
    }

    #[test]
    fn a_path_generated_twice_is_an_error() {
        let mut files = vec![file("lib.rs", "one"), file("lib.rs", "one")];
        let error = replace_exactly(&mut files, Path::new("lib.rs"), "one", "1", 1).unwrap_err();
        assert_eq!(error.to_string(), "lib.rs: generated more than once");
        assert!(files.iter().all(|file| file.content == "one"));
    }

    #[test]
    fn an_empty_search_text_is_an_error() {
        let mut files = vec![file("lib.rs", "one")];
        let error = replace_exactly(&mut files, Path::new("lib.rs"), "", "1", 4).unwrap_err();
        assert_eq!(error.to_string(), "lib.rs: the text to replace is empty");
    }
}
