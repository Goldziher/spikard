//! Memory and ownership checks of the exported C ABI, called the way a C program calls it.
//!
//! `scripts/ci/python/sanitize_ffi.py miri` runs this file under Miri, so it stays free of sockets, files and
//! foreign code.

use std::ffi::{CStr, CString, c_char};
use std::ptr;

use spikard_ffi::{
    spikard_cors_config_free, spikard_cors_config_from_json, spikard_cors_config_is_origin_allowed,
    spikard_cors_config_to_json, spikard_free_bytes, spikard_free_string, spikard_last_error_code,
    spikard_last_error_context, spikard_problem_details_free, spikard_problem_details_from_json,
    spikard_problem_details_to_json, spikard_problem_details_with_detail, spikard_upload_file_as_bytes,
    spikard_upload_file_content, spikard_upload_file_filename, spikard_upload_file_free, spikard_upload_file_from_json,
    spikard_upload_file_has_size, spikard_upload_file_to_json, spikard_version,
};

const CONVERSION_ERROR: i32 = 1;
const INVALID_HANDLE_ERROR: i32 = 4;

const CORS: &CStr = c"{\"allowed_origins\":[\"https://example.com\"],\"allowed_methods\":[\"GET\"]}";
const UPLOAD: &CStr = c"{\"filename\":\"a.txt\",\"content\":\"hello\"}";
const PROBLEM: &CStr = c"{\"type\":\"about:blank\",\"title\":\"Not Found\",\"status\":404}";

/// Code and message of the last failure on this thread.
fn last_error() -> (i32, String) {
    // SAFETY: neither call takes a pointer, and the message is copied before the next ABI call.
    unsafe {
        let code = spikard_last_error_code();
        let context = spikard_last_error_context();
        let message = if context.is_null() {
            String::new()
        } else {
            CStr::from_ptr(context).to_str().expect("UTF-8 message").to_owned()
        };
        (code, message)
    }
}

/// Copy a string the library returned, then release it.
fn take_string(pointer: *mut c_char) -> String {
    assert!(!pointer.is_null(), "no string returned: {:?}", last_error());
    // SAFETY: the library returned this non-null string and it is released once.
    unsafe {
        let text = CStr::from_ptr(pointer).to_str().expect("UTF-8 string").to_owned();
        spikard_free_string(pointer);
        text
    }
}

fn cors() -> u64 {
    // SAFETY: the argument is a NUL-terminated string.
    let handle = unsafe { spikard_cors_config_from_json(CORS.as_ptr()) };
    assert_ne!(handle, 0, "{:?}", last_error());
    handle
}

fn upload(json: &CStr) -> u64 {
    // SAFETY: the argument is a NUL-terminated string.
    let handle = unsafe { spikard_upload_file_from_json(json.as_ptr()) };
    assert_ne!(handle, 0, "{:?}", last_error());
    handle
}

/// The half of a handle that names its slot in the registry; the other half is the generation.
fn slot(handle: u64) -> u64 {
    handle & u64::from(u32::MAX)
}

/// Every use of `handle` as a CORS configuration or an upload must report an invalid handle for `reason`.
fn assert_rejected(handle: u64, reason: &str) {
    let expected = (INVALID_HANDLE_ERROR, reason.to_owned());
    let (mut bytes, mut len, mut cap) = (ptr::null_mut(), 0, 0);
    // SAFETY: a handle is a plain number the registry looks up; every pointer is valid for the call.
    unsafe {
        assert!(spikard_cors_config_to_json(handle).is_null());
        assert_eq!(last_error(), expected);
        assert_eq!(spikard_cors_config_is_origin_allowed(handle, c"*".as_ptr()), 0);
        assert_eq!(last_error(), expected);
        assert!(spikard_upload_file_to_json(handle).is_null());
        assert_eq!(last_error(), expected);
        assert_eq!(
            spikard_upload_file_as_bytes(handle, &raw mut bytes, &raw mut len, &raw mut cap),
            -1
        );
        assert_eq!(last_error(), expected);
    }
    assert!(bytes.is_null(), "a failed call must not write its out-parameters");
}

#[test]
fn zero_handle_is_an_error() {
    assert_rejected(0, "zero is not a valid handle");
}

#[test]
fn freeing_a_zero_handle_does_nothing() {
    // SAFETY: zero is documented as accepted by every free function.
    unsafe { spikard_cors_config_free(0) };
    assert_eq!(last_error(), (0, String::new()));
}

#[test]
fn handle_that_was_never_issued_is_an_error() {
    assert_rejected(u64::MAX, "handle refers to an unknown slot");
    // The generation half is set and the slot half is not. ~keep
    assert_rejected(1 << 32, "handle refers to an unknown slot");
}

#[test]
fn freed_handle_is_stale() {
    let handle = cors();
    // SAFETY: the handle is live.
    unsafe { spikard_cors_config_free(handle) };
    assert_eq!(last_error().0, 0);
    assert_rejected(handle, "handle generation is stale");
}

#[test]
fn second_free_is_an_error() {
    let handle = upload(UPLOAD);
    // SAFETY: the second call passes a stale handle, which the registry must reject.
    unsafe {
        spikard_upload_file_free(handle);
        assert_eq!(last_error().0, 0);
        spikard_upload_file_free(handle);
    }
    assert_eq!(
        last_error(),
        (INVALID_HANDLE_ERROR, "handle generation is stale".to_owned())
    );
}

#[test]
fn stale_handle_does_not_reach_the_object_that_took_its_slot() {
    let stale = cors();
    // SAFETY: the handle is live.
    unsafe { spikard_cors_config_free(stale) };
    let mut live = Vec::new();
    // Freed slots are reused first, but a parallel test can hold this one for a moment. ~keep
    while live.last().is_none_or(|&handle| slot(handle) != slot(stale)) {
        assert!(live.len() < 1_000, "no new handle took the freed slot");
        live.push(cors());
        std::thread::yield_now();
    }
    assert!(!live.contains(&stale));
    assert_rejected(stale, "handle generation is stale");
    for handle in live {
        // SAFETY: the handle is live.
        unsafe { spikard_cors_config_free(handle) };
        assert_eq!(last_error().0, 0);
    }
}

#[test]
fn handle_of_another_type_is_an_error() {
    let wrong_type = (INVALID_HANDLE_ERROR, "handle has the wrong type".to_owned());
    let handle = upload(UPLOAD);
    // SAFETY: the registry must reject a handle of another type without touching the object.
    unsafe {
        assert!(spikard_cors_config_to_json(handle).is_null());
        assert_eq!(last_error(), wrong_type);
        assert_eq!(spikard_cors_config_is_origin_allowed(handle, c"*".as_ptr()), 0);
        assert_eq!(last_error(), wrong_type);
        assert_eq!(spikard_problem_details_with_detail(handle, c"detail".as_ptr()), 0);
        assert_eq!(last_error(), wrong_type);
        spikard_cors_config_free(handle);
        assert_eq!(last_error(), wrong_type);
    }
    // SAFETY: the failed calls above must have left the handle live.
    unsafe {
        assert_eq!(take_string(spikard_upload_file_filename(handle)), "a.txt");
        spikard_upload_file_free(handle);
    }
    assert_eq!(last_error().0, 0);
}

#[test]
fn consuming_call_replaces_the_handle() {
    // SAFETY: every handle is live when it is passed, except where the error is asserted.
    unsafe {
        let first = spikard_problem_details_from_json(PROBLEM.as_ptr());
        assert_ne!(first, 0, "{:?}", last_error());
        let second = spikard_problem_details_with_detail(first, c"no such item".as_ptr());
        assert_ne!(second, 0, "{:?}", last_error());
        assert!(spikard_problem_details_to_json(first).is_null());
        assert_eq!(last_error().0, INVALID_HANDLE_ERROR);
        assert!(take_string(spikard_problem_details_to_json(second)).contains("no such item"));
        spikard_problem_details_free(second);
    }
    assert_eq!(last_error().0, 0);
}

#[test]
fn string_belongs_to_the_caller() {
    let handle = cors();
    // SAFETY: the handle is live until it is freed; the string outlives it.
    let (json, second) = unsafe {
        let json = spikard_cors_config_to_json(handle);
        let second = spikard_cors_config_to_json(handle);
        spikard_cors_config_free(handle);
        (json, second)
    };
    assert_ne!(json, second, "each call must allocate");
    assert!(take_string(json).contains("https://example.com"));
    assert!(take_string(second).contains("https://example.com"));
}

#[test]
fn freeing_null_does_nothing() {
    // SAFETY: both functions document null as accepted.
    unsafe {
        spikard_free_string(ptr::null_mut());
        spikard_free_bytes(ptr::null_mut(), 3, 3);
    }
    assert_eq!(last_error().0, 0);
}

#[test]
fn unusable_json_is_an_error() {
    let invalid_utf8 = CString::new([b'"', 0xff, b'"']).expect("no NUL byte");
    for json in [ptr::null(), invalid_utf8.as_ptr(), c"{".as_ptr(), c"[]".as_ptr()] {
        // SAFETY: the argument is null or NUL-terminated.
        assert_eq!(unsafe { spikard_cors_config_from_json(json) }, 0);
        let (code, message) = last_error();
        assert_ne!(code, 0);
        assert!(!message.is_empty());
    }
}

#[test]
fn value_with_an_interior_nul_is_an_error() {
    let handle = upload(c"{\"filename\":\"a\\u0000b\"}");
    // SAFETY: the handle is live.
    unsafe {
        assert!(spikard_upload_file_filename(handle).is_null());
        let (code, message) = last_error();
        assert_eq!(code, CONVERSION_ERROR);
        assert!(message.contains("interior NUL"), "{message}");
        spikard_upload_file_free(handle);
    }
}

#[test]
fn byte_buffer_belongs_to_the_caller() {
    for (json, expected) in [(UPLOAD, &b"hello"[..]), (c"{\"filename\":\"empty\"}", &b""[..])] {
        let handle = upload(json);
        let (mut bytes, mut len, mut cap) = (ptr::null_mut(), usize::MAX, usize::MAX);
        // SAFETY: the out-parameters are valid, and the buffer is read and released with the reported length.
        unsafe {
            assert_eq!(
                spikard_upload_file_as_bytes(handle, &raw mut bytes, &raw mut len, &raw mut cap),
                0
            );
            spikard_upload_file_free(handle);
            assert!(!bytes.is_null());
            assert_eq!(len, cap);
            assert_eq!(std::slice::from_raw_parts(bytes, len), expected);
            spikard_free_bytes(bytes, len, cap);
        }
        assert_eq!(last_error().0, 0);
    }
}

#[test]
fn byte_buffer_with_mismatched_length_is_not_freed() {
    let handle = upload(UPLOAD);
    let (mut bytes, mut len, mut cap) = (ptr::null_mut(), 0, 0);
    // SAFETY: the refused call must leave the buffer allocated, so the second one releases it.
    unsafe {
        assert_eq!(
            spikard_upload_file_as_bytes(handle, &raw mut bytes, &raw mut len, &raw mut cap),
            0
        );
        spikard_free_bytes(bytes, len, cap + 1);
        assert_ne!(last_error().0, 0);
        assert_eq!(std::slice::from_raw_parts(bytes, len), b"hello");
        spikard_free_bytes(bytes, len, cap);
        assert_eq!(last_error().0, 0);
        spikard_upload_file_free(handle);
    }
}

#[test]
fn null_out_parameter_is_an_error() {
    let handle = upload(UPLOAD);
    // SAFETY: null out-parameters must be refused before anything is written.
    unsafe {
        let status = spikard_upload_file_as_bytes(handle, ptr::null_mut(), ptr::null_mut(), ptr::null_mut());
        assert_eq!(status, -1);
        assert_ne!(last_error().0, 0);
        spikard_upload_file_free(handle);
    }
}

#[test]
fn borrowed_pointers_stay_valid_while_their_owner_lives() {
    let handle = upload(UPLOAD);
    let mut len = 0;
    // SAFETY: the handle outlives the borrowed bytes, and the version string is static.
    unsafe {
        let content = spikard_upload_file_content(handle, &raw mut len);
        assert_eq!(spikard_upload_file_has_size(handle), 1);
        assert_eq!(std::slice::from_raw_parts(content, len), b"hello");
        spikard_upload_file_free(handle);
        assert_eq!(
            CStr::from_ptr(spikard_version()).to_str(),
            Ok(env!("CARGO_PKG_VERSION"))
        );
    }
}

#[test]
fn only_one_of_two_concurrent_frees_succeeds() {
    let handle = cors();
    let codes = [(); 2].map(|()| {
        std::thread::spawn(move || {
            // SAFETY: the losing call passes a stale handle, which the registry must reject.
            unsafe { spikard_cors_config_free(handle) };
            last_error().0
        })
    });
    let mut codes = codes.map(|thread| thread.join().expect("free must not panic"));
    codes.sort_unstable();
    assert_eq!(codes, [0, INVALID_HANDLE_ERROR]);
}

#[test]
fn free_during_a_read_is_not_a_use_after_free() {
    let handle = cors();
    let reader = std::thread::spawn(move || {
        for _ in 0..8 {
            // SAFETY: the handle is live or stale, and a returned string belongs to this thread.
            let json = unsafe { spikard_cors_config_to_json(handle) };
            if json.is_null() {
                assert_eq!(last_error().0, INVALID_HANDLE_ERROR);
            } else {
                assert!(take_string(json).contains("https://example.com"));
            }
        }
    });
    // SAFETY: this is the only free of the handle.
    unsafe { spikard_cors_config_free(handle) };
    assert_eq!(last_error().0, 0);
    reader.join().expect("a read must not panic");
}
