//! Literals and comments shared by the language modules.

use super::Escaped;

/// Characters that end a line in at least one of the languages, or in an editor.
const fn is_line_break(character: char) -> bool {
    matches!(
        character,
        '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
    )
}

/// Characters a reader cannot see: controls, direction marks and other formatting. The two joiners
/// (U+200C and U+200D) are not among them, because scripts and emoji need them.
const fn is_invisible(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{61c}'
                | '\u{200b}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{206f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
        )
}

/// `text` in double quotes. A backslash precedes the characters in `special`, and `code_point`
/// writes the invisible ones.
pub(super) fn double_quoted(text: &str, special: &[char], code_point: fn(char) -> String) -> Escaped {
    let mut literal = String::with_capacity(text.len() + 2);
    literal.push('"');
    for character in text.chars() {
        match character {
            '\n' => literal.push_str("\\n"),
            '\r' => literal.push_str("\\r"),
            '\t' => literal.push_str("\\t"),
            '"' | '\\' => literal.extend(['\\', character]),
            _ if special.contains(&character) => literal.extend(['\\', character]),
            _ if is_invisible(character) => literal.push_str(&code_point(character)),
            _ => literal.push(character),
        }
    }
    literal.push('"');
    Escaped(literal)
}

/// `\u{1f600}`, which every language but Python understands.
pub(super) fn braced_code_point(character: char) -> String {
    format!("\\u{{{:x}}}", u32::from(character))
}

/// The lines of `text` without trailing white space, invisible characters, and blank lines at either
/// end.
pub(super) fn lines(text: &str) -> Vec<String> {
    let text = text.replace("\r\n", "\n");
    let lines: Vec<String> = text
        .split(is_line_break)
        .map(|line| {
            line.trim_end()
                .chars()
                .map(|character| {
                    if character != '\t' && is_invisible(character) {
                        char::REPLACEMENT_CHARACTER
                    } else {
                        character
                    }
                })
                .collect()
        })
        .collect();
    let has_text = |line: &String| !line.is_empty();
    let first = lines.iter().position(has_text).unwrap_or(lines.len());
    let end = lines.iter().rposition(has_text).map_or(first, |last| last + 1);
    lines[first..end].to_vec()
}

/// `lines` joined so that every line but the first and the blank ones starts at column `indent`.
pub(super) fn join(lines: &[String], indent: usize) -> String {
    let margin = " ".repeat(indent);
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            text.push('\n');
            if !line.is_empty() {
                text.push_str(&margin);
            }
        }
        text.push_str(line);
    }
    text
}

/// `text` with `marker` before every line, after `defuse` has been applied to it.
pub(super) fn line_comment(text: &str, indent: usize, marker: &str, defuse: fn(&str) -> String) -> Escaped {
    let mut lines = lines(text);
    if lines.is_empty() {
        lines.push(String::new());
    }
    let lines: Vec<String> = lines
        .iter()
        .map(|line| {
            if line.is_empty() {
                marker.to_owned()
            } else {
                format!("{marker} {}", defuse(line))
            }
        })
        .collect();
    Escaped(join(&lines, indent))
}

/// `text` as a `/** */` comment.
pub(super) fn block_comment(text: &str, indent: usize) -> Escaped {
    let lines: Vec<String> = lines(text)
        .iter()
        .map(|line| escape_tags(line).replace("*/", "*\\/"))
        .collect();
    Escaped(match lines.as_slice() {
        [] => "/** */".to_owned(),
        [line] => format!("/** {line} */"),
        _ => {
            let body = lines.iter().map(|line| match line.as_str() {
                "" => " *".to_owned(),
                line => format!(" * {line}"),
            });
            let block: Vec<String> = std::iter::once("/**".to_owned())
                .chain(body)
                .chain([" */".to_owned()])
                .collect();
            join(&block, indent)
        }
    })
}

/// `line` with a backslash before every `@` that could start a tag or directive. The one in an email
/// address cannot.
pub(super) fn escape_tags(line: &str) -> String {
    let mut escaped = String::with_capacity(line.len());
    let mut previous = None;
    for character in line.chars() {
        if character == '@' && !previous.is_some_and(char::is_alphanumeric) {
            escaped.push('\\');
        }
        escaped.push(character);
        previous = Some(character);
    }
    escaped
}

/// `line` with a backslash after every `coding` that a `:` or `=` follows. Python and Ruby read a
/// comment such as `coding: latin-1` at the top of a file as its encoding.
pub(super) fn break_encoding_declaration(line: &str) -> String {
    const KEY: &str = "coding";
    let lower_case = line.to_ascii_lowercase();
    let mut broken = String::with_capacity(line.len());
    let mut copied = 0;
    for (start, _) in lower_case.match_indices(KEY) {
        let after_key = &line[start + KEY.len()..];
        let assignment = after_key.trim_start();
        if assignment.starts_with([':', '=']) {
            let position = line.len() - assignment.len();
            broken.push_str(&line[copied..position]);
            broken.push('\\');
            copied = position;
        }
    }
    broken.push_str(&line[copied..]);
    broken
}

#[cfg(test)]
mod tests {
    use super::{block_comment, break_encoding_declaration, escape_tags, lines};

    #[test]
    fn lines_split_at_every_line_break_and_drop_blank_ends() {
        assert_eq!(
            lines("\n \r\n a \rb\u{2028}\u{85}c\u{b}d\n\n"),
            [" a", "b", "", "c", "d"]
        );
        assert!(lines(" \n\t\r\n").is_empty());
    }

    #[test]
    fn lines_replace_invisible_characters_but_keep_tabs_and_joiners() {
        assert_eq!(lines("a\tb\0c\u{202e}d\u{200d}e"), ["a\tb\u{fffd}c\u{fffd}d\u{200d}e"]);
    }

    #[test]
    fn a_block_comment_cannot_be_closed_by_its_text() {
        assert_eq!(block_comment("a */ b **/", 0).as_str(), "/** a *\\/ b **\\/ */");
        assert_eq!(
            block_comment("one\n\n/ two", 2).as_str(),
            "/**\n   * one\n   *\n   * / two\n   */"
        );
    }

    #[test]
    fn only_an_at_sign_that_starts_a_word_is_escaped() {
        assert_eq!(
            escape_tags("@param a@b.example {@link}"),
            "\\@param a@b.example {\\@link}"
        );
    }

    #[test]
    fn an_encoding_declaration_is_broken() {
        assert_eq!(
            break_encoding_declaration("-*- Coding : x; encoding=y"),
            "-*- Coding \\: x; encoding\\=y"
        );
        assert_eq!(break_encoding_declaration("coding style"), "coding style");
    }
}
