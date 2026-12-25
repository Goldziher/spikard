//! Where generated files go.
//!
//! Titles, message names and other text of a spec end up in file names. [`output_path`] is the one
//! place that turns them into a path, so no spec can name a file outside the output directory.

use std::path::{Path, PathBuf};

use crate::escape::spell_out;

/// Longest file name without its extension. File systems allow 255 bytes for the whole name.
const MAX_LENGTH: usize = 120;

/// Stands in for a name without letters or digits.
const FALLBACK: &str = "unnamed";

/// Names that Windows reserves for devices, also with an extension.
const DEVICES: [&str; 4] = ["con", "prn", "aux", "nul"];

/// The file `name` with `extension` directly below `root`.
///
/// ASCII letters keep their case, because some languages and tools match a file name with the name it
/// declares. Digits, `-` and `_` stay as well. A non-ASCII letter becomes `u` and its code point, and
/// everything else separates words with one `-`. The result does not depend on the platform.
///
/// Two names can become one path, also only on a file system that ignores case. The caller has to
/// refuse such a run instead of writing one file over the other.
#[must_use]
pub fn output_path(root: &Path, name: &str, extension: &str) -> PathBuf {
    root.join(format!("{}.{extension}", slug(name)))
}

fn slug(name: &str) -> String {
    let mut slug = String::with_capacity(name.len());
    for character in spell_out(name).chars() {
        if character.is_ascii_alphanumeric() || character == '_' {
            slug.push(character);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(MAX_LENGTH);
    let slug = slug.trim_end_matches('-');
    if slug.is_empty() {
        FALLBACK.to_owned()
    } else if is_device(slug) {
        format!("{slug}_")
    } else {
        slug.to_owned()
    }
}

fn is_device(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let port = |prefix| {
        name.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() == 1 && rest.starts_with(|digit: char| digit.is_ascii_digit()))
    };
    DEVICES.contains(&name.as_str()) || port("com") || port("lpt")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_becomes_one_portable_file_name() {
        for (name, expected) in [
            ("chatMessage", "chatMessage"),
            ("user_created", "user_created"),
            ("User Created  Event", "User-Created-Event"),
            ("user.created/v2", "user-created-v2"),
            ("  what?! (really)  ", "what-really"),
            ("größe", "gr-u00f6-u00df-e"),
            ("名前", "u540d-u524d"),
            ("a\u{202e}b", "a-b"),
            ("tab\tnew\nline\0", "tab-new-line"),
            ("Con", "Con_"),
            ("lpt1", "lpt1_"),
            ("console", "console"),
            ("community", "community"),
            ("...", "unnamed"),
            ("", "unnamed"),
        ] {
            assert_eq!(
                output_path(Path::new("out"), name, "json"),
                Path::new("out").join(format!("{expected}.json")),
                "{name:?}"
            );
        }
    }

    #[test]
    fn no_name_leaves_the_output_directory() {
        let root = Path::new("out");
        for name in [
            "../../etc/passwd",
            "/etc/passwd",
            "..",
            "C:\\Windows\\system.ini",
            "\\\\server\\share",
            "a/../../b",
            "file:stream",
        ] {
            let path = output_path(root, name, "json");
            assert_eq!(path.parent(), Some(root), "{name:?} became {}", path.display());
            assert_eq!(path.extension().and_then(|extension| extension.to_str()), Some("json"));
        }
    }

    #[test]
    fn a_long_name_is_cut_to_what_every_file_system_accepts() {
        let path = output_path(Path::new("out"), &"long name ".repeat(100), "json");
        let name = path.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        assert!(name.len() <= MAX_LENGTH + ".json".len(), "{name}");
        assert!(name.starts_with("long-name-long-name"), "{name}");
        assert!(!name.contains("-.json"), "{name}");
    }
}
