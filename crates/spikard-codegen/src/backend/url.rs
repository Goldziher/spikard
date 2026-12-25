//! Percent-encoding.

use std::fmt::Write as _;

/// `text` with an escape for every byte that `is_kept` refuses.
pub(super) fn encode(text: &str, is_kept: impl Fn(u8) -> bool) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii() && is_kept(byte) {
            encoded.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

/// `text` as one segment of a URL. Every character but the unreserved ones is percent-encoded.
pub(super) fn segment(text: &str) -> String {
    encode(text, |byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::segment;

    #[test]
    fn a_segment_holds_no_delimiter() {
        assert_eq!(segment("a-1/b c?#\u{e9}"), "a-1%2Fb%20c%3F%23%C3%A9");
    }
}
