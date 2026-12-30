//! Leaks memory on purpose, for the `leak` run of `JsonBridgeTest.java`.
//!
//! `spikard-jni` exports no function that returns memory the caller has to free, so a test cannot make it leak.
//! `scripts/ci/python/sanitize_ffi.py jni` compiles this file with the same flags as `libspikard_jni` to show that
//! a leak of a native library in the JVM is reported. It is not a cargo target.

use std::ffi::c_void;

const LEAKED_BYTES: usize = 64;

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_spikard_PlantedLeak_leak(_env: *mut c_void, _class: *mut c_void) -> i32 {
    let leaked: &mut Vec<u8> = Box::leak(Box::new(vec![1; LEAKED_BYTES]));
    std::hint::black_box(leaked);
    1
}
