//! Regular expressions of JSON Schema (ECMA 262) in other languages.

/// Escapes that mean the same in every language.
const ESCAPES: &str = "dDwWsSbBnrtfv0123456789";

/// `pattern` when it uses only syntax that means the same in JavaScript, Python and Ruby.
pub(super) fn portable(pattern: &str) -> Option<String> {
    let mut characters = pattern.chars();
    while let Some(character) = characters.next() {
        if character == '\\' {
            let escaped = characters.next()?;
            if escaped.is_ascii_alphanumeric() && !ESCAPES.contains(escaped) {
                return None;
            }
        }
    }
    let known_groups = pattern
        .split("(?")
        .skip(1)
        .all(|rest| [":", "=", "!", "<=", "<!"].iter().any(|group| rest.starts_with(group)));
    known_groups.then(|| pattern.to_owned())
}

/// `pattern` for Ruby, where `^` and `$` match at every line and a class can contain classes.
pub(super) fn ruby(pattern: &str) -> Option<String> {
    let pattern = portable(pattern)?;
    let (start, rest) = pattern
        .strip_prefix('^')
        .map_or(("", pattern.as_str()), |rest| ("\\A", rest));
    let escaped_end = rest.ends_with("\\$");
    let (middle, end) = match rest.strip_suffix('$') {
        Some(middle) if !escaped_end => (middle, "\\z"),
        _ => (rest, ""),
    };
    // An alternative would need the anchors on each side.
    let anchored = !(start.is_empty() && end.is_empty());
    let mut in_class = false;
    let mut depth = 0_u32;
    let mut characters = middle.chars().peekable();
    while let Some(character) = characters.next() {
        match character {
            '\\' => {
                characters.next();
            }
            '[' if in_class => return None,
            '&' if in_class && characters.peek() == Some(&'&') => return None,
            '[' => {
                in_class = true;
                characters.next_if_eq(&'^');
            }
            ']' => in_class = false,
            '(' if !in_class => depth += 1,
            ')' if !in_class => depth = depth.saturating_sub(1),
            '^' | '$' if !in_class => return None,
            '|' if !in_class && depth == 0 && anchored => return None,
            _ => {}
        }
    }
    Some(format!("{start}{middle}{end}"))
}

#[cfg(test)]
mod tests {
    use super::{portable, ruby};

    #[test]
    fn syntax_that_differs_is_refused() {
        for pattern in ["^[a-z]+$", r"\d{4}-\d{2}", r"a\/b", "(?:a|b)(?=c)", r"\\p"] {
            assert_eq!(portable(pattern).as_deref(), Some(pattern));
        }
        for pattern in [r"\p{L}", r"\u0041", "(?<year>a)", "(?i)a", "a\\"] {
            assert_eq!(portable(pattern), None, "{pattern}");
        }
    }

    #[test]
    fn ruby_anchors_match_the_whole_text() {
        for (pattern, expected) in [
            ("^[a-z]+$", Some(r"\A[a-z]+\z")),
            ("[^a]$", Some(r"[^a]\z")),
            ("a|b", Some("a|b")),
            ("^(a|b)", Some(r"\A(a|b)")),
            (r"^cost\$", Some(r"\Acost\$")),
            ("^a|b$", None),
            ("(^a)", None),
            ("[a[b]", None),
            ("[a&&b]", None),
        ] {
            assert_eq!(ruby(pattern).as_deref(), expected, "{pattern}");
        }
    }
}
