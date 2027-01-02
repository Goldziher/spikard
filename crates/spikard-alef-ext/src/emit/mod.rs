//! Per-language emission dispatch for the HTTP extension.

pub mod abi;
pub mod app_routes;
pub mod c_abi_calls;
pub mod csharp;
pub mod dart;
pub mod ffi;
pub mod ffi_string;
pub mod go;
pub mod go_errors;
pub mod go_native;
pub mod go_server;
pub mod java;
pub mod java_ffi;
pub mod java_json;
pub mod jni;
pub mod kotlin;
pub mod magnus;
pub mod mutators;
pub mod napi;
pub mod node_request;
pub mod panics;
pub mod php;
pub mod problem;
pub mod problem_codes;
pub mod pyo3;
pub mod rewrite;
pub mod rustler;
pub mod safety;
pub mod service_api;
pub mod swift;
pub mod tier;
pub mod wasm;
pub mod zig;

use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;

/// Dispatch to the correct language emitter.
///
/// # Errors
///
/// Returns an error if the selected language emitter fails to render templates.
pub fn emit_for_language(
    api: &ApiSurface,
    cfg: &HttpExtensionConfig,
    language: Language,
) -> Result<Vec<GeneratedFile>> {
    match language {
        Language::Python => pyo3::emit(api, cfg),
        Language::Node => napi::emit(api, cfg),
        Language::Ruby => magnus::emit(api, cfg),
        Language::Php => php::emit(api, cfg),
        Language::Elixir => rustler::emit(api, cfg),
        Language::Go => go::emit(api, cfg),
        Language::Csharp => csharp::emit(api, cfg),
        Language::Kotlin | Language::KotlinAndroid => kotlin::emit(api, cfg),
        Language::Dart => dart::emit(api, cfg),
        Language::Swift => swift::emit(api, cfg),
        Language::Zig => zig::emit(api, cfg),
        Language::Jni
        | Language::Java
        | Language::Ffi
        | Language::Wasm
        | Language::R
        | Language::Rust
        | Language::Gleam
        | Language::C => Ok(vec![]),
    }
}
