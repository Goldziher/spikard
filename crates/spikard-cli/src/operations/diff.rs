//! Unified diffs that `patch -p1` applies in the project root.

use similar::TextDiff;

/// The diff that turns `old` into `new`, or nothing if they are equal. `path` is relative to the
/// project root and has `/` separators. Without `old` the diff creates the file.
pub(super) fn unified(path: &str, old: Option<&str>, new: &str) -> String {
    let (before, after) = (lines(old.unwrap_or_default()), lines(new));
    let diff = TextDiff::configure()
        .newline_terminated(true)
        .diff_slices(&before, &after);
    let old_name = old.map_or_else(|| "/dev/null".to_string(), |_| file_name("a", path));
    diff.unified_diff().header(&old_name, &file_name("b", path)).to_string()
}

/// Only `\n` ends a line of a patch, so another line break inside a line is part of it.
fn lines(text: &str) -> Vec<&str> {
    text.split_inclusive('\n').collect()
}

/// A tab ends a name with spaces, because `patch` otherwise reads the rest as a date.
fn file_name(side: &str, path: &str) -> String {
    let end = if path.contains(char::is_whitespace) { "\t" } else { "" };
    format!("{side}/{path}{end}")
}

#[cfg(test)]
mod tests {
    use super::unified;

    #[test]
    fn a_changed_file_has_both_names_and_three_lines_of_context() {
        let old = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        assert_eq!(
            unified("src/api.py", Some(old), &old.replace('5', "five")),
            "--- a/src/api.py\n+++ b/src/api.py\n@@ -2,7 +2,7 @@\n 2\n 3\n 4\n-5\n+five\n 6\n 7\n 8\n"
        );
    }

    #[test]
    fn a_new_file_is_created_from_nothing() {
        assert_eq!(
            unified("my app/api.py", None, "a = 1\n"),
            "--- /dev/null\n+++ b/my app/api.py\t\n@@ -0,0 +1 @@\n+a = 1\n"
        );
    }

    #[test]
    fn equal_files_have_no_diff() {
        assert_eq!(unified("api.py", Some("a = 1\n"), "a = 1\n"), "");
    }

    #[test]
    fn a_missing_last_line_break_is_marked() {
        assert_eq!(
            unified("a.json", Some("{}"), "{}\n"),
            "--- a/a.json\n+++ b/a.json\n@@ -1 +1 @@\n-{}\n\\ No newline at end of file\n+{}\n"
        );
    }

    #[test]
    fn a_carriage_return_does_not_end_a_line() {
        assert_eq!(
            unified("a.txt", Some("a\rb\n"), "a\rc\n"),
            "--- a/a.txt\n+++ b/a.txt\n@@ -1 +1 @@\n-a\rb\n+a\rc\n"
        );
    }
}
