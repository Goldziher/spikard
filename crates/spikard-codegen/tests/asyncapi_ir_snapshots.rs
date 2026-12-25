//! Builds the representation of every WebSocket and SSE document in `testing_data/asyncapi_schemas`.
//!
//! The snapshots are in `tests/fixtures/ir/asyncapi`. After an intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-codegen --test asyncapi_ir_snapshots` and review
//! the diff.

mod golden;

use std::collections::BTreeSet;
use std::path::Path;

use golden::{Files, assert_tree, read, tree};
use serde_json::Value;
use spikard_codegen::frontend::{Parsed, asyncapi};
use spikard_codegen::ir::{Api, ParameterLocation, Shape, StreamTransport};

const SPECS: &str = "../../testing_data/asyncapi_schemas";
const SNAPSHOTS: &str = "tests/fixtures/ir/asyncapi";
const WEBSOCKET: &str = "websocket_chat.json";
const EVENTS: &str = "sse_events.yaml";
/// Refused by the front end, which `asyncapi_frontend` tests.
const KAFKA: &str = "pubsub_kafka.json";

/// The names of the documents.
fn specs() -> BTreeSet<String> {
    tree(&Path::new(env!("CARGO_MANIFEST_DIR")).join(SPECS))
}

fn parse(name: &str) -> Parsed {
    asyncapi::parse(&read(&format!("{SPECS}/{name}"))).unwrap_or_else(|error| panic!("{name}: {error}"))
}

/// The document as plain JSON, read without the front end.
fn raw(name: &str) -> Value {
    let text = read(&format!("{SPECS}/{name}"));
    serde_json::from_str(&text)
        .or_else(|_| serde_saphyr::from_str(&text))
        .unwrap_or_else(|error| panic!("{name}: {error}"))
}

#[test]
fn every_supported_spec_matches_its_snapshot() {
    assert_eq!(
        specs(),
        BTreeSet::from([WEBSOCKET, EVENTS, KAFKA].map(str::to_owned)),
        "a new document needs a snapshot or a test that it is refused"
    );
    let snapshots: Files = [WEBSOCKET, EVENTS]
        .into_iter()
        .map(|name| {
            let mut text = serde_json::to_string_pretty(&parse(name)).expect("the representation serialises");
            text.push('\n');
            (format!("{name}.ir.json"), text)
        })
        .collect();
    assert_tree(SNAPSHOTS, &snapshots);
}

/// Everything `spec` declares that `api` lacks: channels, their parameters and messages, schemas and
/// their properties.
fn missing_from_ir(spec: &Value, api: &Api) -> Vec<String> {
    let mut missing = Vec::new();
    for (id, channel) in entries(&spec["channels"]) {
        let Some(stream) = api.streams.iter().find(|stream| stream.id == *id) else {
            missing.push(format!("channel {id}"));
            continue;
        };
        if channel["address"] != stream.address.as_str() {
            missing.push(format!("address {id}"));
        }
        for (name, _) in entries(&channel["parameters"]) {
            let present = stream
                .parameters
                .iter()
                .any(|parameter| parameter.name == *name && parameter.location == ParameterLocation::Path);
            if !present {
                missing.push(format!("parameter {id} {name}"));
            }
        }
        for (key, _) in entries(&channel["messages"]) {
            // The payload has to lead to a type with a definition, not to any value.
            let present = stream.messages.iter().any(|message| {
                message.name == *key
                    && message
                        .payload
                        .type_name()
                        .is_some_and(|name| api.types.contains_key(name))
            });
            if !present {
                missing.push(format!("message {id} {key}"));
            }
        }
    }
    for (name, schema) in entries(&spec["components"]["schemas"]) {
        let Some(definition) = api.types.get(name) else {
            missing.push(format!("schema {name}"));
            continue;
        };
        for (property, _) in entries(&schema["properties"]) {
            let present = matches!(
                &definition.shape,
                Shape::Struct { fields, .. } if fields.iter().any(|field| field.name == *property)
            );
            if !present {
                missing.push(format!("property {name}.{property}"));
            }
        }
    }
    missing
}

fn entries(value: &Value) -> impl Iterator<Item = (&String, &Value)> {
    value.as_object().into_iter().flatten()
}

#[test]
fn every_channel_parameter_message_and_schema_is_in_the_ir() {
    for (name, transport, channels) in [
        (WEBSOCKET, StreamTransport::WebSocket, 3),
        (EVENTS, StreamTransport::ServerSentEvents, 5),
    ] {
        let api = parse(name).api;
        assert_eq!(api.streams.len(), channels, "{name}");
        assert!(
            api.streams.iter().all(|stream| stream.transport == transport),
            "{name} is not all {transport:?}"
        );
        assert_eq!(missing_from_ir(&raw(name), &api), Vec::<String>::new(), "{name}");
    }
}

/// The check above must notice a front end that drops something, so drop one thing of each kind.
#[test]
fn a_dropped_construct_is_reported() {
    let spec = raw(WEBSOCKET);
    let api = parse(WEBSOCKET).api;

    let mut without_channel = api.clone();
    without_channel.streams.retain(|stream| stream.id != "presence");
    assert_eq!(missing_from_ir(&spec, &without_channel), ["channel presence"]);

    let mut without_parameter = api.clone();
    for stream in &mut without_parameter.streams {
        stream.parameters.retain(|parameter| parameter.name != "roomId");
    }
    assert_eq!(missing_from_ir(&spec, &without_parameter), ["parameter chat roomId"]);

    let mut without_message = api.clone();
    for stream in &mut without_message.streams {
        stream.messages.retain(|message| message.name != "userLeft");
    }
    assert_eq!(missing_from_ir(&spec, &without_message), ["message chat userLeft"]);

    let mut without_field = api;
    if let Some(definition) = without_field.types.get_mut("User")
        && let Shape::Struct { fields, .. } = &mut definition.shape
    {
        fields.retain(|field| field.name != "status");
    }
    assert_eq!(missing_from_ir(&spec, &without_field), ["property User.status"]);
}
