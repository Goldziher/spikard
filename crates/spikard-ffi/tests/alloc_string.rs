//! `spikard_alloc_string` creates strings that `spikard_free_string` frees.

use spikard_ffi::{spikard_alloc_string, spikard_free_string, spikard_last_error_code, spikard_last_error_context};
use std::ffi::CStr;
use std::ptr;

#[test]
fn a_string_holds_a_copy_of_the_text() {
    for text in ["", "{}", "caf\u{e9} \u{1f600}"] {
        // SAFETY: the pointer and the length describe `text`.
        let string = unsafe { spikard_alloc_string(text.as_ptr(), text.len()) };
        assert!(!string.is_null(), "{text:?}");
        // SAFETY: the library returned a string, and nothing has freed it.
        assert_eq!(unsafe { CStr::from_ptr(string) }.to_bytes(), text.as_bytes());
        // SAFETY: as above; nothing uses the string afterwards.
        unsafe { spikard_free_string(string) };
    }
}

#[test]
fn text_that_a_c_string_cannot_hold_is_an_error() {
    // SAFETY: the pointer and the length describe the literal.
    let string = unsafe { spikard_alloc_string(b"a\0b".as_ptr(), 3) };
    assert!(string.is_null());
    // SAFETY: neither function takes a pointer.
    let (code, context) = unsafe { (spikard_last_error_code(), spikard_last_error_context()) };
    assert_eq!(code, 1, "SpikardErrorCodeConversion");
    assert!(!context.is_null());
    // SAFETY: the last error is a string that lives until the next call on this thread.
    assert!(unsafe { CStr::from_ptr(context) }.to_string_lossy().contains("nul"));
}

#[test]
fn a_null_pointer_is_an_error_unless_the_text_is_empty() {
    // SAFETY: a null pointer is allowed in both calls; the first one describes no bytes.
    let (empty, missing) = unsafe {
        (
            spikard_alloc_string(ptr::null(), 0),
            spikard_alloc_string(ptr::null(), 1),
        )
    };
    assert!(!empty.is_null());
    assert!(missing.is_null());
    // SAFETY: the function has no arguments.
    assert_eq!(
        unsafe { spikard_last_error_code() },
        6,
        "SpikardErrorCodeInvalidArgument"
    );
    // SAFETY: the library returned the string, and nothing uses it afterwards.
    unsafe { spikard_free_string(empty) };
}
