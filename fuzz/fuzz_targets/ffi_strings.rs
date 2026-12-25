//! C ABI entry points that accept strings.
//!
//! Input: the name of an entry in [`ENTRIES`], a line feed, then the string to pass. The string ends
//! at the first NUL and need not be UTF-8. `fuzz/run.py --check` fails when an entry point of
//! `spikard-ffi` that takes a string is not called here.
//!
//! libFuzzer's panic hook aborts the process, so a panic is reported even though the C ABI catches it.

#![no_main]

use libfuzzer_sys::{Corpus, fuzz_target};
use serde_json::Value;
use spikard_ffi::service::*;
use spikard_ffi::*;
use spikard_fuzz::{planted_bug, split_line};
use std::ffi::{CStr, CString, c_char, c_void};
use std::ptr::{null, null_mut};

type FromString = unsafe extern "C" fn(*const c_char) -> u64;
type ToJson = unsafe extern "C" fn(u64) -> *mut c_char;
type Apply = unsafe extern "C" fn(u64, *const c_char) -> u64;
type Free = unsafe extern "C" fn(u64);
type Callback = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_char;
type FreeResponse = unsafe extern "C" fn(*mut c_char);
type FreeContext = unsafe extern "C" fn(*mut c_void);
type AddRoute = unsafe extern "C" fn(
    u64,
    Option<Callback>,
    Option<FreeResponse>,
    *mut c_void,
    Option<FreeContext>,
    *const c_char,
) -> i32;

/// How an entry point is called with the input string.
enum Entry {
    /// Parses JSON into a handle that can be written back as JSON.
    Json(FromString, ToJson, Free),
    /// Builds a handle from the string.
    Create(FromString, Free),
    /// Consumes a handle and returns a changed one.
    Apply(fn() -> u64, Apply, Free),
    /// Everything else.
    Call(fn(*const c_char)),
}

/// Pass the string to the entry point and release what it returns.
///
/// Every handle is freed exactly once: `Apply` functions take ownership of the handle they are given.
fn run(entry: &Entry, text: &CStr) {
    let text = text.as_ptr();
    // SAFETY: `text` is NUL-terminated and outlives the calls, and a zero handle is accepted by `free`.
    unsafe {
        match entry {
            Entry::Json(from_json, to_json, free) => {
                let handle = from_json(text);
                if handle != 0 {
                    let json = to_json(handle);
                    assert!(!json.is_null(), "a parsed value does not serialize");
                    let bytes = CStr::from_ptr(json).to_bytes();
                    serde_json::from_slice::<Value>(bytes).expect("the output is JSON");
                    planted_bug(bytes);
                    spikard_free_string(json);
                }
                free(handle);
            }
            Entry::Create(create, free) => free(create(text)),
            Entry::Apply(create, apply, free) => free(apply(create(), text)),
            Entry::Call(call) => call(text),
        }
    }
}

fn route_builder() -> u64 {
    // SAFETY: the path is a NUL-terminated literal.
    unsafe { spikard_route_builder_new(0, c"/items/{id}".as_ptr()) }
}

fn response() -> u64 {
    // SAFETY: the JSON is a NUL-terminated literal.
    unsafe { spikard_response_from_json(c"{\"status_code\":200,\"headers\":{}}".as_ptr()) }
}

fn sse_event() -> u64 {
    // SAFETY: the JSON is a NUL-terminated literal.
    unsafe { spikard_sse_event_from_json(c"{\"data\":1}".as_ptr()) }
}

fn problem_details() -> u64 {
    // SAFETY: the function takes no pointers.
    unsafe { spikard_problem_details_default() }
}

fn graphql_route() -> u64 {
    // SAFETY: the function takes no pointers.
    unsafe { spikard_graph_ql_route_config_new() }
}

fn cors_checks(text: *const c_char) {
    // SAFETY: `text` is NUL-terminated, and the handle is live until it is freed here.
    unsafe {
        let handle = spikard_cors_config_default();
        spikard_cors_config_is_origin_allowed(handle, text);
        spikard_cors_config_is_method_allowed(handle, text);
        spikard_cors_config_free(handle);
    }
}

fn response_fields(text: *const c_char) {
    // SAFETY: `text` is NUL-terminated, the optional arguments may be null, and the handle is live
    // until it is freed here.
    unsafe {
        let handle = response();
        spikard_response_set_header(handle, text, text);
        spikard_response_set_cookie(handle, text, text, 1, 1, i64::MAX, null(), null(), null());
        spikard_response_set_cookie(handle, text, text, 0, 0, 0, text, text, text);
        spikard_free_string(spikard_response_to_json(handle));
        spikard_response_free(handle);
    }
}

fn enum_names(text: *const c_char) {
    // SAFETY: `text` is NUL-terminated.
    unsafe {
        spikard_lifecycle_hook_phase_from_str(text);
        spikard_method_from_str(text);
        spikard_security_scheme_info_from_str(text);
        spikard_snapshot_error_from_str(text);
        spikard_web_socket_message_from_str(text);
    }
}

fn new_route(text: *const c_char) {
    // SAFETY: `text` is NUL-terminated.
    unsafe { spikard_route_builder_free(spikard_route_builder_new(1, text)) }
}

extern "C" fn no_response(_context: *mut c_void, _request: *const c_char) -> *mut c_char {
    null_mut()
}

extern "C" fn keep_response(_response: *mut c_char) {}

fn app_routes(path: *const c_char) {
    const ADD_ROUTE: [AddRoute; 9] = [
        spikard_app_connect,
        spikard_app_delete,
        spikard_app_get,
        spikard_app_head,
        spikard_app_options,
        spikard_app_patch,
        spikard_app_post,
        spikard_app_put,
        spikard_app_trace,
    ];
    let app = spikard_app_new();
    for add_route in ADD_ROUTE {
        // SAFETY: `path` is NUL-terminated, the callbacks do not unwind, and there is no context to free.
        unsafe { add_route(app, Some(no_response), Some(keep_response), null_mut(), None, path) };
    }
    spikard_app_free(app);
}

const ENTRIES: &[(&str, Entry)] = &[
    (
        "api_key_auth_config",
        Entry::Json(
            spikard_api_key_auth_config_from_json,
            spikard_api_key_auth_config_to_json,
            spikard_api_key_auth_config_free,
        ),
    ),
    (
        "api_key_config",
        Entry::Json(
            spikard_api_key_config_from_json,
            spikard_api_key_config_to_json,
            spikard_api_key_config_free,
        ),
    ),
    (
        "async_api_config",
        Entry::Json(
            spikard_async_api_config_from_json,
            spikard_async_api_config_to_json,
            spikard_async_api_config_free,
        ),
    ),
    (
        "authorization_config",
        Entry::Json(
            spikard_authorization_config_from_json,
            spikard_authorization_config_to_json,
            spikard_authorization_config_free,
        ),
    ),
    (
        "background_job_metadata",
        Entry::Json(
            spikard_background_job_metadata_from_json,
            spikard_background_job_metadata_to_json,
            spikard_background_job_metadata_free,
        ),
    ),
    (
        "background_task_config",
        Entry::Json(
            spikard_background_task_config_from_json,
            spikard_background_task_config_to_json,
            spikard_background_task_config_free,
        ),
    ),
    (
        "compression_config",
        Entry::Json(
            spikard_compression_config_from_json,
            spikard_compression_config_to_json,
            spikard_compression_config_free,
        ),
    ),
    (
        "contact_info",
        Entry::Json(
            spikard_contact_info_from_json,
            spikard_contact_info_to_json,
            spikard_contact_info_free,
        ),
    ),
    (
        "cors_config",
        Entry::Json(
            spikard_cors_config_from_json,
            spikard_cors_config_to_json,
            spikard_cors_config_free,
        ),
    ),
    (
        "dynamic_schema_config",
        Entry::Json(
            spikard_dynamic_schema_config_from_json,
            spikard_dynamic_schema_config_to_json,
            spikard_dynamic_schema_config_free,
        ),
    ),
    (
        "field_error_spec",
        Entry::Json(
            spikard_field_error_spec_from_json,
            spikard_field_error_spec_to_json,
            spikard_field_error_spec_free,
        ),
    ),
    (
        "full_schema_config",
        Entry::Json(
            spikard_full_schema_config_from_json,
            spikard_full_schema_config_to_json,
            spikard_full_schema_config_free,
        ),
    ),
    (
        "grpc_config",
        Entry::Json(
            spikard_grpc_config_from_json,
            spikard_grpc_config_to_json,
            spikard_grpc_config_free,
        ),
    ),
    (
        "json_rpc_config",
        Entry::Json(
            spikard_json_rpc_config_from_json,
            spikard_json_rpc_config_to_json,
            spikard_json_rpc_config_free,
        ),
    ),
    (
        "json_rpc_method_info",
        Entry::Json(
            spikard_json_rpc_method_info_from_json,
            spikard_json_rpc_method_info_to_json,
            spikard_json_rpc_method_info_free,
        ),
    ),
    (
        "jwt_auth_config",
        Entry::Json(
            spikard_jwt_auth_config_from_json,
            spikard_jwt_auth_config_to_json,
            spikard_jwt_auth_config_free,
        ),
    ),
    (
        "jwt_config",
        Entry::Json(
            spikard_jwt_config_from_json,
            spikard_jwt_config_to_json,
            spikard_jwt_config_free,
        ),
    ),
    (
        "license_info",
        Entry::Json(
            spikard_license_info_from_json,
            spikard_license_info_to_json,
            spikard_license_info_free,
        ),
    ),
    (
        "lifecycle_hook_ref",
        Entry::Json(
            spikard_lifecycle_hook_ref_from_json,
            spikard_lifecycle_hook_ref_to_json,
            spikard_lifecycle_hook_ref_free,
        ),
    ),
    (
        "lifecycle_hooks_config",
        Entry::Json(
            spikard_lifecycle_hooks_config_from_json,
            spikard_lifecycle_hooks_config_to_json,
            spikard_lifecycle_hooks_config_free,
        ),
    ),
    ("method", Entry::Create(spikard_method_from_json, spikard_method_free)),
    (
        "open_api_config",
        Entry::Json(
            spikard_open_api_config_from_json,
            spikard_open_api_config_to_json,
            spikard_open_api_config_free,
        ),
    ),
    (
        "parse_result",
        Entry::Json(
            spikard_parse_result_from_json,
            spikard_parse_result_to_json,
            spikard_parse_result_free,
        ),
    ),
    (
        "parsed_channel",
        Entry::Json(
            spikard_parsed_channel_from_json,
            spikard_parsed_channel_to_json,
            spikard_parsed_channel_free,
        ),
    ),
    (
        "parsed_message",
        Entry::Json(
            spikard_parsed_message_from_json,
            spikard_parsed_message_to_json,
            spikard_parsed_message_free,
        ),
    ),
    (
        "parsed_operation",
        Entry::Json(
            spikard_parsed_operation_from_json,
            spikard_parsed_operation_to_json,
            spikard_parsed_operation_free,
        ),
    ),
    (
        "problem_details",
        Entry::Json(
            spikard_problem_details_from_json,
            spikard_problem_details_to_json,
            spikard_problem_details_free,
        ),
    ),
    (
        "query_mutation_config",
        Entry::Json(
            spikard_query_mutation_config_from_json,
            spikard_query_mutation_config_to_json,
            spikard_query_mutation_config_free,
        ),
    ),
    (
        "query_only_config",
        Entry::Json(
            spikard_query_only_config_from_json,
            spikard_query_only_config_to_json,
            spikard_query_only_config_free,
        ),
    ),
    (
        "rate_limit_config",
        Entry::Json(
            spikard_rate_limit_config_from_json,
            spikard_rate_limit_config_to_json,
            spikard_rate_limit_config_free,
        ),
    ),
    (
        "request_id_config",
        Entry::Json(
            spikard_request_id_config_from_json,
            spikard_request_id_config_to_json,
            spikard_request_id_config_free,
        ),
    ),
    (
        "response",
        Entry::Json(
            spikard_response_from_json,
            spikard_response_to_json,
            spikard_response_free,
        ),
    ),
    (
        "schema_config",
        Entry::Json(
            spikard_schema_config_from_json,
            spikard_schema_config_to_json,
            spikard_schema_config_free,
        ),
    ),
    (
        "server_config",
        Entry::Json(
            spikard_server_config_from_json,
            spikard_server_config_to_json,
            spikard_server_config_free,
        ),
    ),
    (
        "server_info",
        Entry::Json(
            spikard_server_info_from_json,
            spikard_server_info_to_json,
            spikard_server_info_free,
        ),
    ),
    (
        "sse_event",
        Entry::Json(
            spikard_sse_event_from_json,
            spikard_sse_event_to_json,
            spikard_sse_event_free,
        ),
    ),
    (
        "static_files_config",
        Entry::Json(
            spikard_static_files_config_from_json,
            spikard_static_files_config_to_json,
            spikard_static_files_config_free,
        ),
    ),
    (
        "upload_file",
        Entry::Json(
            spikard_upload_file_from_json,
            spikard_upload_file_to_json,
            spikard_upload_file_free,
        ),
    ),
    (
        "problem_details_bad_request",
        Entry::Create(spikard_problem_details_bad_request, spikard_problem_details_free),
    ),
    (
        "problem_details_internal_server_error",
        Entry::Create(
            spikard_problem_details_internal_server_error,
            spikard_problem_details_free,
        ),
    ),
    (
        "problem_details_method_not_allowed",
        Entry::Create(spikard_problem_details_method_not_allowed, spikard_problem_details_free),
    ),
    (
        "problem_details_not_found",
        Entry::Create(spikard_problem_details_not_found, spikard_problem_details_free),
    ),
    (
        "problem_details_with_detail",
        Entry::Apply(
            problem_details,
            spikard_problem_details_with_detail,
            spikard_problem_details_free,
        ),
    ),
    (
        "problem_details_with_instance",
        Entry::Apply(
            problem_details,
            spikard_problem_details_with_instance,
            spikard_problem_details_free,
        ),
    ),
    (
        "graph_ql_route_config_description",
        Entry::Apply(
            graphql_route,
            spikard_graph_ql_route_config_description,
            spikard_graph_ql_route_config_free,
        ),
    ),
    (
        "graph_ql_route_config_method",
        Entry::Apply(
            graphql_route,
            spikard_graph_ql_route_config_method,
            spikard_graph_ql_route_config_free,
        ),
    ),
    (
        "graph_ql_route_config_path",
        Entry::Apply(
            graphql_route,
            spikard_graph_ql_route_config_path,
            spikard_graph_ql_route_config_free,
        ),
    ),
    (
        "sse_event_with_id",
        Entry::Apply(sse_event, spikard_sse_event_with_id, spikard_sse_event_free),
    ),
    (
        "route_builder_file_params_json",
        Entry::Apply(
            route_builder,
            spikard_route_builder_file_params_json,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_handler_dependencies",
        Entry::Apply(
            route_builder,
            spikard_route_builder_handler_dependencies,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_handler_name",
        Entry::Apply(
            route_builder,
            spikard_route_builder_handler_name,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_openrpc_spec",
        Entry::Apply(
            route_builder,
            spikard_route_builder_openrpc_spec,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_params_schema_json",
        Entry::Apply(
            route_builder,
            spikard_route_builder_params_schema_json,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_request_schema_json",
        Entry::Apply(
            route_builder,
            spikard_route_builder_request_schema_json,
            spikard_route_builder_free,
        ),
    ),
    (
        "route_builder_response_schema_json",
        Entry::Apply(
            route_builder,
            spikard_route_builder_response_schema_json,
            spikard_route_builder_free,
        ),
    ),
    ("app_routes", Entry::Call(app_routes)),
    ("cors_checks", Entry::Call(cors_checks)),
    ("enum_names", Entry::Call(enum_names)),
    ("new_route", Entry::Call(new_route)),
    ("response_fields", Entry::Call(response_fields)),
];

fuzz_target!(|data: &[u8]| -> Corpus {
    let (name, text) = split_line(data);
    let Some((_, entry)) = ENTRIES.iter().find(|(known, _)| known.as_bytes() == name) else {
        return Corpus::Reject;
    };
    let text = text.split(|&byte| byte == 0).next().unwrap_or_default();
    run(entry, &CString::new(text).expect("the text ends before the first NUL"));
    Corpus::Keep
});
