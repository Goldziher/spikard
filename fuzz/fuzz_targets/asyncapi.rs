//! AsyncAPI documents, through the loader behind `spikard generate asyncapi` and the server's parser.
//!
//! `POST /asyncapi/parse` and `/asyncapi/validate` take a JSON document from the client, so the target
//! also validates a payload against every message the document declares.
//!
//! Input: the document as JSON or YAML.

#![no_main]

use libfuzzer_sys::fuzz_target;
use serde_json::{Value, json};
use spikard_cli::codegen::parse_asyncapi_schema;
use spikard_fuzz::{planted_bug, with_file};
use spikard_http::{parse_asyncapi_value, validate_message};

fuzz_target!(|data: &[u8]| {
    let _ = with_file("asyncapi.yaml", data, parse_asyncapi_schema);

    let Ok(document) = serde_json::from_slice::<Value>(data) else {
        return;
    };
    let Ok(parsed) = parse_asyncapi_value(&document) else {
        return;
    };
    for channel in &parsed.channels {
        for message in &channel.messages {
            // A schema that does not compile is an error, not a panic.
            let _ = validate_message(&document, &channel.name, message, &json!({}));
        }
    }
    planted_bug(&serde_json::to_vec(&parsed).expect("the result serializes"));
});
