//! Text that has a format, a length and a pattern.

use regex_syntax::hir::{Class, ClassUnicodeRange, Hir, HirKind, Look};

use crate::ir::Constraints;

/// The length after which a pattern is given up.
const MAX_LENGTH: usize = 1024;
/// The repetitions that are added at most to reach a length.
const MAX_REPETITIONS: u32 = 256;

/// Text with this format that keeps the limits, or `None` if none was found.
pub(super) fn text(format: Option<&str>, constraints: &Constraints) -> Option<String> {
    let least = usize::try_from(constraints.min_length.unwrap_or(0)).ok()?;
    let most = constraints
        .max_length
        .map_or(MAX_LENGTH, |most| usize::try_from(most).unwrap_or(MAX_LENGTH));
    if let Some(pattern) = &constraints.pattern {
        // Text that is not empty is the better example.
        return matching(pattern, least.max(1), most).or_else(|| matching(pattern, least, most));
    }
    let known = match format {
        Some("uuid") => "00000000-0000-4000-8000-000000000001",
        Some("date") => "2026-01-01",
        Some("date-time") => "2026-01-01T00:00:00Z",
        Some("time") => "00:00:00Z",
        Some("duration") => "P1D",
        Some("email" | "idn-email") => "user@example.com",
        Some("hostname" | "idn-hostname") => "example.com",
        Some("ipv4") => "192.0.2.1",
        Some("ipv6") => "2001:db8::1",
        Some("uri" | "url" | "iri") => "https://example.com/",
        Some("uri-reference" | "iri-reference") => "/",
        Some("byte") => "c2FtcGxl",
        _ => {
            let length = "string"
                .len()
                .clamp(least.min(MAX_LENGTH), most.max(least.min(MAX_LENGTH)));
            return Some("string".chars().cycle().take(length).collect());
        }
    };
    Some(known.to_owned())
}

/// Whether the generated types accept `text`: some languages parse these formats.
pub(super) fn is_well_formed(text: &str, format: Option<&str>) -> bool {
    match format {
        Some("uuid") => has_form(text, "xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"),
        Some("date") => has_form(text, "0000-00-00"),
        Some("date-time") => text
            .split_at_checked("0000-00-00T00:00:00".len())
            .is_some_and(|(time, rest)| {
                let zone = rest.strip_prefix('.').map_or(rest, |rest| {
                    rest.trim_start_matches(|digit: char| digit.is_ascii_digit())
                });
                has_form(time, "0000-00-00T00:00:00")
                    && (zone == "Z" || has_form(zone, "+00:00") || has_form(zone, "-00:00"))
            }),
        _ => true,
    }
}

/// `form` has `0` for a digit and `x` for a hexadecimal digit.
fn has_form(text: &str, form: &str) -> bool {
    text.len() == form.len()
        && text.chars().zip(form.chars()).all(|(found, expected)| match expected {
            '0' => found.is_ascii_digit(),
            'x' => found.is_ascii_hexdigit(),
            expected => found == expected,
        })
}

/// Text with `least` to `most` characters that matches `pattern`.
fn matching(pattern: &str, least: usize, most: usize) -> Option<String> {
    let pattern = regex_syntax::parse(pattern).ok()?;
    (0..=MAX_REPETITIONS).find_map(|extra| {
        let mut writer = Writer {
            text: String::new(),
            extra,
            ended: false,
        };
        writer.write(&pattern)?;
        (least..=most)
            .contains(&writer.text.chars().count())
            .then_some(writer.text)
    })
}

struct Writer {
    text: String,
    /// Repetitions beyond the smallest number.
    extra: u32,
    /// Whether an anchor allows no more text.
    ended: bool,
}

impl Writer {
    /// Append text that matches `pattern`. `None` if that is not possible here.
    fn write(&mut self, pattern: &Hir) -> Option<()> {
        match pattern.kind() {
            HirKind::Empty => Some(()),
            HirKind::Literal(literal) => self.push(std::str::from_utf8(&literal.0).ok()?),
            HirKind::Class(class) => self.push(character(class)?.encode_utf8(&mut [0; 4])),
            HirKind::Look(Look::Start | Look::StartLF) => self.text.is_empty().then_some(()),
            HirKind::Look(Look::End | Look::EndLF) => {
                self.ended = true;
                Some(())
            }
            HirKind::Look(_) => None,
            HirKind::Repetition(repetition) => {
                let count = repetition.min.saturating_add(self.extra);
                let count = repetition.max.map_or(count, |most| count.min(most));
                for _ in 0..count {
                    let length = self.text.len();
                    self.write(&repetition.sub)?;
                    if self.text.len() == length {
                        break;
                    }
                }
                Some(())
            }
            HirKind::Capture(capture) => self.write(&capture.sub),
            HirKind::Concat(patterns) => patterns.iter().try_for_each(|pattern| self.write(pattern)),
            HirKind::Alternation(patterns) => patterns.iter().find_map(|pattern| {
                let (length, ended) = (self.text.len(), self.ended);
                let written = self.write(pattern);
                if written.is_none() {
                    self.text.truncate(length);
                    self.ended = ended;
                }
                written
            }),
        }
    }

    fn push(&mut self, text: &str) -> Option<()> {
        if self.ended || self.text.len() + text.len() > MAX_LENGTH {
            return None;
        }
        self.text.push_str(text);
        Some(())
    }
}

/// A character of the class, if possible one that is plain to read.
fn character(class: &Class) -> Option<char> {
    let Class::Unicode(class) = class else {
        return None;
    };
    let contains = |character: char| {
        class
            .iter()
            .any(|range| (range.start()..=range.end()).contains(&character))
    };
    "aA0 "
        .chars()
        .find(|character| contains(*character))
        .or_else(|| ('!'..='~').find(|character| contains(*character)))
        .or_else(|| class.iter().next().map(ClassUnicodeRange::start))
}

#[cfg(test)]
mod tests {
    use super::{is_well_formed, matching};

    #[test]
    fn a_pattern_is_matched_within_the_length() {
        for (pattern, least, most, expected) in [
            ("^[a-z]+(-[a-z]+)*$", 1, 10, Some("a")),
            ("^[a-z]{2,}$", 5, 10, Some("aaaaa")),
            ("^(?:cat|dog)$", 0, 10, Some("cat")),
            ("[^/]", 1, 1, Some("a")),
            ("(a$|b)c", 0, 10, None),
            ("a^b", 0, 10, None),
            ("^a{5}$", 0, 4, None),
            ("(a+)\\1", 0, 10, None),
        ] {
            assert_eq!(matching(pattern, least, most).as_deref(), expected, "{pattern}");
        }
    }

    #[test]
    fn formats_that_a_type_parses_are_checked() {
        for (text, format, expected) in [
            ("2026-01-01T00:00:00Z", "date-time", true),
            ("2026-01-01T00:00:00.123+02:00", "date-time", true),
            ("2026-01-01 00:00", "date-time", false),
            ("2026-1-1", "date", false),
            ("anything", "color", true),
        ] {
            assert_eq!(is_well_formed(text, Some(format)), expected, "{text}");
        }
    }
}
