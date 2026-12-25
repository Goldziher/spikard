//! The limits of a validation report: its size does not follow the size of the rejected value.

use super::ValidationErrorDetail;
use super::compile::json_len_within;
use serde::Serialize;
use serde_json::Value;
use std::borrow::Cow;
use std::fmt::{self, Write as _};

/// The most failures that are described for one value. The rest are left out.
pub const MAX_FAILURES: usize = 100;

/// The most bytes that the entries of one report take as compact JSON. The bracket around them makes it 64 KiB.
const MAX_REPORT_BYTES: usize = 64 * 1_024 - 1;

/// The most bytes of a text that can quote the rejected value.
pub const MAX_TEXT_BYTES: usize = 1_024;

/// The most bytes of a property name that comes from the rejected value.
pub(super) const MAX_NAME_BYTES: usize = 256;

/// The most bytes of the names in the path to a rejected value.
pub(super) const MAX_PATH_BYTES: usize = 8 * 1_024;

/// Stands for what was left out at the end of a text or a path.
pub(super) const CUT_MARK: &str = "...";

/// The most memory that the validator may take to describe the failures of one value, by [`can_be_described`].
const MAX_DESCRIPTION_BYTES: usize = 128 * 1_024 * 1_024;

/// About what the validator allocates for one failure, without the path to the value.
const FAILURE_BYTES: usize = 200;

/// About what an index adds to a path.
const INDEX_BYTES: usize = 8;

/// The part of the size of a report that is not used yet.
pub struct ReportBudget {
    remaining: usize,
}

impl ReportBudget {
    pub(super) const fn new() -> Self {
        Self {
            remaining: MAX_REPORT_BYTES,
        }
    }

    /// Whether `part` still fits. If it does, it is counted.
    pub fn charge<T: Serialize + ?Sized>(&mut self, part: &T) -> bool {
        // One byte is for the comma after an entry. ~keep
        let Some(length) = json_len_within(part, self.remaining.saturating_sub(1)) else {
            return false;
        };
        self.remaining -= length + 1;
        true
    }

    /// Whether the report takes `entry`. It always takes the first one, so that a failure never looks like a success.
    ///
    /// Only text of the schema, such as a long `enum`, can make the first one too large.
    pub(super) fn admits<T: Serialize + ?Sized>(&mut self, entry: &T) -> bool {
        let is_first = self.remaining == MAX_REPORT_BYTES;
        if self.charge(entry) {
            return true;
        }
        if is_first {
            self.remaining = 0;
        }
        is_first
    }

    /// A copy of `value`, or `null` if it does not fit.
    pub fn copy(&mut self, value: &Value) -> Value {
        if self.charge(value) { value.clone() } else { Value::Null }
    }
}

/// The first `entries`, as many as a report takes. `input` then gives each its rejected value.
///
/// The texts come first, so that a large rejected value does not displace the failures after it.
pub fn bounded<R>(
    entries: impl IntoIterator<Item = (ValidationErrorDetail, R)>,
    input: impl Fn(&R, &mut ReportBudget) -> Value,
) -> Vec<ValidationErrorDetail> {
    let mut budget = ReportBudget::new();
    let mut admitted = Vec::new();
    for (detail, rejected) in entries.into_iter().take(MAX_FAILURES) {
        if !budget.admits(&detail) {
            break;
        }
        admitted.push((detail, rejected));
    }
    admitted
        .into_iter()
        .map(|(mut detail, rejected)| {
            detail.input = input(&rejected, &mut budget);
            detail
        })
        .collect()
}

/// `text`, or its first `max_bytes` bytes and a mark if it is longer.
pub fn shortened(text: &str, max_bytes: usize) -> Cow<'_, str> {
    if text.len() <= max_bytes {
        Cow::Borrowed(text)
    } else {
        Cow::Owned(format!("{}{CUT_MARK}", &text[..text.floor_char_boundary(max_bytes)]))
    }
}

/// The start of a text, written without producing the rest of it.
pub(super) struct TextStart {
    text: String,
    pub(super) is_cut: bool,
}

impl TextStart {
    pub(super) fn of(message: &impl fmt::Display) -> Self {
        let mut start = Self {
            text: String::new(),
            is_cut: false,
        };
        start.is_cut = write!(start, "{message}").is_err();
        start
    }

    pub(super) fn into_text(mut self) -> String {
        if self.is_cut {
            self.text.push_str(CUT_MARK);
        }
        self.text
    }
}

impl fmt::Write for TextStart {
    fn write_str(&mut self, part: &str) -> fmt::Result {
        let room = MAX_TEXT_BYTES - self.text.len();
        self.text.push_str(&part[..part.floor_char_boundary(room)]);
        if part.len() > room { Err(fmt::Error) } else { Ok(()) }
    }
}

/// Whether the validator may list the failures of `data`, by an estimate of one failure for every value in it.
///
/// The iterator of the validator is not lazy, so the limits of a report come too late for this.
pub(super) fn can_be_described(data: &Value) -> bool {
    fn charge(value: &Value, path_bytes: usize, remaining: &mut usize) -> bool {
        let Some(rest) = remaining.checked_sub(FAILURE_BYTES + path_bytes) else {
            return false;
        };
        *remaining = rest;
        match value {
            Value::Array(items) => items
                .iter()
                .all(|item| charge(item, path_bytes + INDEX_BYTES, remaining)),
            Value::Object(members) => members
                .iter()
                .all(|(name, member)| charge(member, path_bytes + 1 + name.len(), remaining)),
            _ => true,
        }
    }

    let mut remaining = MAX_DESCRIPTION_BYTES;
    charge(data, 0, &mut remaining)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_long_text_is_cut_at_a_character() {
        assert_eq!(shortened("caf\u{e9}", 5), "caf\u{e9}");
        assert_eq!(shortened("caf\u{e9}", 4), "caf...");

        let exact = TextStart::of(&"x".repeat(MAX_TEXT_BYTES));
        assert!(!exact.is_cut);
        assert_eq!(exact.into_text().len(), MAX_TEXT_BYTES);

        let long = TextStart::of(&format!("x{}", "\u{e9}".repeat(MAX_TEXT_BYTES)));
        assert!(long.is_cut);
        assert_eq!(long.into_text().len(), MAX_TEXT_BYTES - 1 + CUT_MARK.len());
    }

    #[test]
    fn many_values_or_long_paths_are_not_described() {
        let values = |count: usize| Value::Array(vec![Value::Null; count]);
        assert!(can_be_described(&values(100_000)));
        assert!(!can_be_described(&values(1_000_000)));

        let long_name = "x".repeat(1_024 * 1_024);
        assert!(can_be_described(&json!({ long_name.as_str(): values(100) })));
        assert!(!can_be_described(&json!({ long_name.as_str(): values(200) })));
    }

    #[test]
    fn the_first_entry_is_taken_whatever_its_size() {
        let mut budget = ReportBudget::new();
        assert!(budget.admits(&"x".repeat(MAX_REPORT_BYTES)));
        assert!(!budget.admits("x"));
        assert_eq!(budget.copy(&json!(1)), Value::Null);
    }

    #[test]
    fn an_entry_that_does_not_fit_leaves_room_for_values() {
        let mut budget = ReportBudget::new();
        assert!(budget.admits("x"));
        assert!(!budget.admits(&"x".repeat(MAX_REPORT_BYTES)));
        assert_eq!(budget.copy(&json!(1)), json!(1));
    }
}
