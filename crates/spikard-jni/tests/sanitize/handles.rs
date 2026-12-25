//! Creates the native handles that `HandleLifecycleTest.java` uses and frees.
//!
//! `spikard-jni` frees handles of these types but exports no function that creates the first one.
//! `scripts/ci/python/sanitize_ffi.py jni` compiles this file against the same `spikard` build as
//! `libspikard_jni`, so both libraries agree on the layout and the allocator. It is not a cargo target.

use std::ffi::c_void;

use spikard::{App, GraphQLRouteConfig, Method, RouteBuilder};

fn into_handle<T>(value: T) -> i64 {
    Box::into_raw(Box::new(value)) as i64
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_spikard_SanitizeHandles_newApp(_env: *mut c_void, _class: *mut c_void) -> i64 {
    into_handle(App::new())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_spikard_SanitizeHandles_newGraphQlRouteConfig(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i64 {
    into_handle(GraphQLRouteConfig::new())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_spikard_SanitizeHandles_newRouteBuilder(_env: *mut c_void, _class: *mut c_void) -> i64 {
    into_handle(RouteBuilder::new(Method::Post, "/items"))
}
