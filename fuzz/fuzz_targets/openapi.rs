//! OpenAPI documents, through the loader behind `spikard generate openapi`.
//!
//! Input: the document as JSON or YAML.

#![no_main]

use libfuzzer_sys::fuzz_target;
use spikard_cli::codegen::parse_openapi_schema;
use spikard_fuzz::{planted_bug, with_file};

fuzz_target!(|data: &[u8]| {
    if let Ok(document) = with_file("openapi.yaml", data, parse_openapi_schema) {
        planted_bug(document.info.title.as_bytes());
    }
});
