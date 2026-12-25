//! Rules of the `AsyncAPI` front end, and the documents of this repository.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use spikard_codegen::CodegenError;
use spikard_codegen::frontend::{DiagnosticKind, Parsed, asyncapi};
use spikard_codegen::ir::{
    ApiKeyLocation, ParameterLocation, SchemeUse, SecurityRequirement, SecuritySchemeKind, Shape, SpecFormat, Stream,
    StreamAction, StreamTransport, Type,
};

// The keys of every object are in alphabetical order: `serde_json` sorts them unless a feature that
// another crate can turn on keeps the order they were written in.

/// A document with one server of this protocol and these other members.
fn document(protocol: &str, members: &Value) -> Value {
    let mut document = json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Test", "version": "1" },
        "servers": { "main": { "host": "localhost", "protocol": protocol } }
    });
    let target = document.as_object_mut().expect("an object");
    for (key, value) in members.as_object().expect("an object") {
        target.insert(key.clone(), value.clone());
    }
    document
}

/// A channel with one message, whose key and payload are `text`.
fn channel(address: &str) -> Value {
    json!({ "address": address, "messages": { "text": { "payload": { "type": "string" } } } })
}

fn parse(document: &Value) -> Parsed {
    asyncapi::parse(&document.to_string()).unwrap_or_else(|error| panic!("{error}"))
}

fn error(document: &Value) -> CodegenError {
    asyncapi::parse(&document.to_string()).expect_err("the document cannot be generated")
}

fn invalid_pointer(document: &Value) -> String {
    match error(document) {
        CodegenError::InvalidSpec { pointer, .. } => pointer,
        other => panic!("expected an invalid spec, got {other}"),
    }
}

fn found(parsed: &Parsed) -> Vec<(DiagnosticKind, &str)> {
    parsed
        .diagnostics
        .iter()
        .map(|diagnostic| (diagnostic.kind, diagnostic.pointer.as_str()))
        .collect()
}

fn assert_no_diagnostics(parsed: &Parsed) {
    assert!(parsed.diagnostics.is_empty(), "{:#?}", parsed.diagnostics);
}

fn stream<'a>(parsed: &'a Parsed, id: &str) -> &'a Stream {
    parsed
        .api
        .streams
        .iter()
        .find(|stream| stream.id == id)
        .unwrap_or_else(|| panic!("no stream {id}"))
}

fn names(stream: &Stream, action: StreamAction) -> Vec<&str> {
    stream
        .messages_for(action)
        .iter()
        .map(|message| message.name.as_str())
        .collect()
}

fn repository_file(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data")
        .join(path);
    fs::read_to_string(&path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

#[test]
fn an_unknown_protocol_names_the_channel_and_the_protocol() {
    let error = error(&document(
        "carrier-pigeon",
        &json!({ "channels": { "loft": channel("/loft") } }),
    ));
    assert!(
        matches!(
            &error,
            CodegenError::UnsupportedProtocol { channel, protocol, .. }
                if channel == "loft" && protocol == "carrier-pigeon"
        ),
        "{error:?}"
    );
    let message = error.to_string();
    assert!(
        message.contains("`loft`") && message.contains("`carrier-pigeon`"),
        "{message}"
    );
}

#[test]
fn a_kafka_document_is_refused_with_its_first_channel() {
    let error = asyncapi::parse(&repository_file("asyncapi_schemas/pubsub_kafka.json")).expect_err("no Kafka runtime");
    assert!(
        matches!(
            &error,
            CodegenError::UnsupportedProtocol { channel, protocol, .. }
                if channel == "user.events" && protocol == "kafka"
        ),
        "{error:?}"
    );
}

#[test]
fn a_channel_without_a_protocol_is_not_assumed_to_be_a_websocket() {
    let without_servers = |channel: Value| {
        json!({
            "asyncapi": "3.0.0",
            "info": { "title": "Test", "version": "1" },
            "channels": { "chat": channel }
        })
    };
    assert_eq!(invalid_pointer(&without_servers(channel("/chat"))), "/channels/chat");

    let mut bound = channel("/chat");
    bound["bindings"] = json!({ "ws": {} });
    let parsed = parse(&without_servers(bound));
    assert_eq!(stream(&parsed, "chat").transport, StreamTransport::WebSocket);
    assert_no_diagnostics(&parsed);
}

#[test]
fn the_servers_of_a_channel_decide_its_transport() {
    let mut document = document(
        "wss",
        &json!({ "channels": { "chat": channel("/chat"), "news": channel("/news") } }),
    );
    document["servers"]["web"] = json!({ "host": "localhost", "protocol": "https", "pathname": "/v1" });
    assert_eq!(invalid_pointer(&document), "/channels/chat", "offered over both");

    document["channels"]["chat"]["servers"] = json!([{ "$ref": "#/servers/main" }]);
    document["channels"]["news"]["servers"] = json!([{ "$ref": "#/servers/web" }]);
    let parsed = parse(&document);
    assert_eq!(stream(&parsed, "chat").transport, StreamTransport::WebSocket);
    assert_eq!(stream(&parsed, "chat").servers, ["main"]);
    assert_eq!(stream(&parsed, "news").transport, StreamTransport::ServerSentEvents);
    let urls: Vec<_> = parsed.api.servers.iter().map(|server| server.url.as_str()).collect();
    assert_eq!(urls, ["wss://localhost", "https://localhost/v1"]);

    // An unsupported server matters only to a channel that is on it.
    document["servers"]["broker"] = json!({ "host": "localhost", "protocol": "amqp" });
    assert_eq!(parse(&document).api.servers.len(), 3);
}

#[test]
fn an_application_that_only_receives_over_http_is_refused() {
    let mut document = document(
        "https",
        &json!({
            "channels": { "hooks": channel("/hooks") },
            "operations": { "onHook": { "action": "receive", "channel": { "$ref": "#/channels/hooks" } } }
        }),
    );
    let error = error(&document);
    assert!(
        matches!(&error, CodegenError::UnsupportedProtocol { channel, protocol, .. } if channel == "hooks" && protocol == "https"),
        "{error:?}"
    );

    document["operations"]["push"] = json!({ "action": "send", "channel": { "$ref": "#/channels/hooks" } });
    let parsed = parse(&document);
    assert_eq!(found(&parsed), [(DiagnosticKind::Unsupported, "/operations/onHook")]);
    let operations = &stream(&parsed, "hooks").operations;
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].id, "push");
    assert_eq!(operations[0].messages, ["text"], "all messages when it lists none");
}

#[test]
fn address_parameters_are_required_strings() {
    let mut document = document(
        "ws",
        &json!({ "channels": { "room": channel("rooms/{id}/{kind}/{lost}") } }),
    );
    document["channels"]["room"]["parameters"] = json!({
        "id": { "$ref": "#/components/parameters/roomId" },
        "kind": { "enum": ["public", "private"], "default": "public", "description": "Who may join" },
        "unused": {}
    });
    document["components"] = json!({
        "parameters": { "roomId": { "description": "The room", "location": "$message.payload#/room" } }
    });
    let parsed = parse(&document);
    let room = stream(&parsed, "room");
    assert_eq!(room.address, "/rooms/{id}/{kind}/{lost}");
    let parameters: Vec<_> = room
        .parameters
        .iter()
        .map(|parameter| (parameter.name.as_str(), parameter.location, parameter.required))
        .collect();
    assert_eq!(
        parameters,
        [
            ("id", ParameterLocation::Path, true),
            ("kind", ParameterLocation::Path, true),
            ("lost", ParameterLocation::Path, true),
        ]
    );
    assert_eq!(room.parameters[0].schema.ty, Type::String { format: None });
    assert_eq!(room.parameters[0].docs.description.as_deref(), Some("The room"));
    assert_eq!(room.parameters[1].schema.type_name(), Some("RoomKind"));
    assert_eq!(room.parameters[1].schema.facets.default, Some(json!("public")));
    assert_eq!(room.parameters[1].docs.description.as_deref(), Some("Who may join"));
    assert!(matches!(&parsed.api.types["RoomKind"].shape, Shape::Enum { values, .. } if values.len() == 2));
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::Unsupported, "/components/parameters/roomId/location"),
            (DiagnosticKind::Conflict, "/channels/room"),
            (DiagnosticKind::Conflict, "/channels/room/parameters/unused"),
        ]
    );
}

#[test]
fn an_address_is_a_path() {
    let query = document("ws", &json!({ "channels": { "room": channel("/rooms?id={id}") } }));
    assert_eq!(invalid_pointer(&query), "/channels/room/address");

    let mut unknown = document("ws", &json!({ "channels": { "room": channel("/rooms") } }));
    unknown["channels"]["room"]["address"] = Value::Null;
    let parsed = parse(&unknown);
    assert_eq!(stream(&parsed, "room").address, "/room");
    assert_eq!(found(&parsed), [(DiagnosticKind::Conflict, "/channels/room")]);
}

#[test]
fn the_ws_binding_declares_the_parameters_of_the_handshake() {
    let mut document = document("ws", &json!({ "channels": { "chat": channel("/chat") } }));
    document["channels"]["chat"]["bindings"] = json!({
        "ws": {
            "query": {
                "type": "object",
                "required": ["token"],
                "properties": { "since": { "type": "integer" }, "token": { "type": "string", "description": "A ticket" } }
            },
            "headers": { "type": "object", "properties": { "X-Client": { "type": "string" } } }
        },
        "amqp": { "is": "queue" }
    });
    let parsed = parse(&document);
    let parameters: Vec<_> = stream(&parsed, "chat")
        .parameters
        .iter()
        .map(|parameter| (parameter.name.as_str(), parameter.location, parameter.required))
        .collect();
    assert_eq!(
        parameters,
        [
            ("since", ParameterLocation::Query, false),
            ("token", ParameterLocation::Query, true),
            ("X-Client", ParameterLocation::Header, false),
        ]
    );
    assert_eq!(
        stream(&parsed, "chat").parameters[1].docs.description.as_deref(),
        Some("A ticket")
    );
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Unsupported, "/channels/chat/bindings/amqp")]
    );
}

#[test]
fn the_http_binding_of_an_operation_declares_the_query_of_an_event_stream() {
    let document = document(
        "http",
        &json!({
            "channels": { "news": channel("/news") },
            "operations": { "publish": {
                "action": "send",
                "channel": { "$ref": "#/channels/news" },
                "bindings": { "http": {
                    "method": "GET",
                    "query": { "type": "object", "properties": { "topic": { "type": "string" } } }
                } }
            } }
        }),
    );
    let parsed = parse(&document);
    let parameters = &stream(&parsed, "news").parameters;
    assert_eq!(parameters.len(), 1);
    assert_eq!(
        (parameters[0].name.as_str(), parameters[0].location),
        ("topic", ParameterLocation::Query)
    );
    assert_no_diagnostics(&parsed);
}

#[test]
fn a_message_wins_over_its_traits_and_a_later_trait_over_an_earlier_one() {
    let mut document = document("ws", &json!({ "channels": { "chat": channel("/chat") } }));
    document["defaultContentType"] = json!("application/cbor");
    document["channels"]["chat"]["messages"] = json!({
        "own": {
            "name": "chat.own",
            "summary": "Own",
            "headers": { "type": "object", "properties": { "trace": { "type": "integer" } } },
            "traits": [{ "$ref": "#/components/messageTraits/first" }, { "$ref": "#/components/messageTraits/second" }],
            "examples": [{ "name": "one", "payload": { "a": 1 } }],
            "correlationId": { "location": "$message.header#/trace" }
        },
        "plain": {}
    });
    document["components"] = json!({ "messageTraits": {
        "first": {
            "summary": "First",
            "description": "First",
            "contentType": "application/json",
            "headers": {
                "type": "object",
                "required": ["tenant"],
                "properties": { "trace": { "type": "string" }, "tenant": { "type": "string" } }
            }
        },
        "second": { "description": "Second" }
    } });
    let parsed = parse(&document);
    assert_no_diagnostics(&parsed);
    let [own, plain] = stream(&parsed, "chat").messages.as_slice() else {
        panic!("two messages");
    };
    assert_eq!(own.declared_name.as_deref(), Some("chat.own"));
    assert_eq!(own.docs.summary.as_deref(), Some("Own"));
    assert_eq!(own.docs.description.as_deref(), Some("Second"));
    assert_eq!(own.docs.examples, [json!({ "a": 1 })]);
    assert_eq!(own.content_type, "application/json");
    assert_eq!(own.correlation_id.as_deref(), Some("$message.header#/trace"));
    let headers: Vec<_> = own
        .headers
        .iter()
        .map(|header| (header.name.as_str(), header.required, &header.schema.ty))
        .collect();
    assert_eq!(
        headers,
        [
            ("trace", false, &Type::Integer { format: None }),
            ("tenant", true, &Type::String { format: None }),
        ]
    );
    assert_eq!(plain.content_type, "application/cbor");
    assert_eq!(plain.payload.ty, Type::Any);
}

#[test]
fn payloads_keep_their_schema_and_other_schema_languages_are_reported() {
    let mut document = document("ws", &json!({ "channels": { "chat": channel("/chat") } }));
    document["channels"]["chat"]["messages"] = json!({
        "avro": { "payload": { "schemaFormat": "application/vnd.apache.avro;version=1.9.0", "schema": { "type": "record" } } },
        "named": { "payload": { "$ref": "#/components/schemas/Named" } },
        "wrapped": { "payload": {
            "schemaFormat": "application/schema+json;version=draft-07",
            "schema": { "type": "object", "properties": { "a": { "type": ["string", "null"] } } }
        } }
    });
    document["components"] = json!({ "schemas": {
        "Named": {
            "schemaFormat": "application/vnd.aai.asyncapi;version=3.0.0",
            "schema": { "type": "object", "properties": { "b": { "const": 1 } } }
        },
        "Record": { "schemaFormat": "application/vnd.apache.avro;version=1.9.0", "schema": { "type": "record" } }
    } });
    let parsed = parse(&document);
    let messages = &stream(&parsed, "chat").messages;
    assert_eq!(messages[0].payload.ty, Type::Any);
    assert_eq!(messages[1].payload.type_name(), Some("Named"));
    assert_eq!(messages[2].payload.type_name(), Some("ChatWrapped"));
    assert!(matches!(&parsed.api.types["Named"].shape, Shape::Struct { fields, .. } if fields[0].name == "b"));
    assert_eq!(parsed.api.types["Record"].shape, Shape::Alias { target: Type::Any });
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::Unsupported, "/components/schemas/Record/schemaFormat"),
            (
                DiagnosticKind::Unsupported,
                "/channels/chat/messages/avro/payload/schemaFormat"
            ),
        ]
    );
}

#[test]
fn schema_keywords_of_openapi_are_applied_and_reported() {
    let mut document = document("ws", &json!({ "channels": {} }));
    document["components"] = json!({ "schemas": {
        "Cat": { "type": "object", "properties": { "kind": { "type": "string" } } },
        "Dog": { "type": "object", "properties": { "kind": { "type": "string" }, "good": { "type": "boolean" } } },
        "Pet": {
            "oneOf": [{ "$ref": "#/components/schemas/Cat" }, { "$ref": "#/components/schemas/Dog" }],
            "discriminator": "kind"
        },
        "Text": { "type": "string", "nullable": true },
        "Titled": { "$ref": "#/components/schemas/Text", "description": "A text" }
    } });
    let parsed = parse(&document);
    assert!(parsed.api.types["Text"].facets.nullable);
    assert_eq!(
        parsed.api.types["Titled"].facets.docs.description.as_deref(),
        Some("A text")
    );
    let Shape::Union {
        discriminator: Some(discriminator),
        ..
    } = &parsed.api.types["Pet"].shape
    else {
        panic!("{:?}", parsed.api.types["Pet"]);
    };
    assert_eq!(discriminator.property, "kind");
    assert_eq!(discriminator.mapping.len(), 2);
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::VersionMismatch, "/components/schemas/Text/nullable"),
            (DiagnosticKind::VersionMismatch, "/components/schemas/Titled"),
        ]
    );
}

#[test]
fn operations_and_replies_name_messages_of_their_channel() {
    let mut document = document(
        "ws",
        &json!({ "channels": { "calls": channel("/calls"), "results": channel("/results") } }),
    );
    document["channels"]["calls"]["messages"] = json!({
        "again": { "$ref": "#/components/messages/Ask" },
        "answer": {},
        "ask": { "$ref": "#/components/messages/Ask" }
    });
    document["components"] = json!({ "messages": { "Ask": {} } });
    document["operations"] = json!({
        "onAny": {
            "action": "receive",
            "channel": { "$ref": "#/channels/calls" },
            "messages": [{ "$ref": "#/components/messages/Ask" }],
            "reply": { "channel": { "$ref": "#/channels/results" }, "address": { "location": "$message.header#/to" } }
        },
        "onAsk": {
            "action": "receive",
            "channel": { "$ref": "#/channels/calls" },
            "messages": [{ "$ref": "#/channels/calls/messages/ask" }],
            "reply": { "messages": [{ "$ref": "#/channels/calls/messages/answer" }] }
        }
    });
    let parsed = parse(&document);
    let calls = stream(&parsed, "calls");
    assert_eq!(calls.operations[0].messages, ["again", "ask"]);
    assert_eq!(calls.operations[1].messages, ["ask"]);
    let replies: Vec<_> = calls
        .operations
        .iter()
        .filter_map(|operation| operation.reply.as_ref())
        .map(|reply| (reply.stream.as_deref(), reply.messages.join(",")))
        .collect();
    assert_eq!(
        replies,
        [(Some("results"), "text".to_owned()), (None, "answer".to_owned())]
    );
    assert_eq!(names(calls, StreamAction::Receive), ["again", "ask"]);
    assert_eq!(names(calls, StreamAction::Send), ["answer"]);
    assert_eq!(
        found(&parsed),
        [(DiagnosticKind::Unsupported, "/operations/onAny/reply/address")]
    );

    document["operations"]["onAsk"]["messages"] = json!([{ "$ref": "#/channels/results/messages/text" }]);
    assert_eq!(invalid_pointer(&document), "/operations/onAsk/messages/0");
}

#[test]
fn security_comes_from_the_servers_and_the_operations() {
    let mut document = document("ws", &json!({ "channels": { "chat": channel("/chat") } }));
    document["servers"]["main"]["security"] = json!([{ "$ref": "#/components/securitySchemes/key" }]);
    document["operations"] = json!({ "onText": {
        "action": "receive",
        "channel": { "$ref": "#/channels/chat" },
        "traits": [{ "security": [{ "type": "openIdConnect", "openIdConnectUrl": "https://id", "scopes": ["chat"] }] }]
    } });
    document["components"] = json!({ "securitySchemes": {
        "key": { "type": "httpApiKey", "in": "header", "name": "X-Key" }
    } });
    let requirement = |scheme: &str, scopes: &[&str]| SecurityRequirement {
        schemes: vec![SchemeUse {
            scheme: scheme.to_owned(),
            scopes: scopes.iter().map(|scope| (*scope).to_owned()).collect(),
        }],
    };
    let parsed = parse(&document);
    let chat = stream(&parsed, "chat");
    assert_eq!(chat.security, [requirement("key", &[])]);
    assert_eq!(chat.operations[0].security, [requirement("OpenIdConnect", &["chat"])]);
    assert_eq!(
        parsed.api.security_schemes["key"].kind,
        SecuritySchemeKind::ApiKey {
            location: ApiKeyLocation::Header,
            name: "X-Key".to_owned()
        }
    );
    assert_no_diagnostics(&parsed);

    // A second server without security does not make the channel public.
    document["servers"]["test"] = json!({ "host": "localhost", "protocol": "ws" });
    let parsed = parse(&document);
    assert_eq!(stream(&parsed, "chat").security, [requirement("key", &[])]);
    assert_eq!(found(&parsed), [(DiagnosticKind::Conflict, "/channels/chat")]);

    document["servers"]["test"]["security"] = json!([{ "type": "http", "scheme": "basic" }]);
    assert_eq!(invalid_pointer(&document), "/channels/chat");
}

#[test]
fn security_that_cannot_be_read_is_an_error() {
    for (security, pointer) in [
        (json!([{ "$ref": "other.yaml#/key" }]), "/servers/main/security/0"),
        (
            json!([{ "$ref": "#/components/securitySchemes/lost" }]),
            "/servers/main/security/0",
        ),
        // The syntax of `AsyncAPI` 2.
        (json!([{ "key": [] }]), "/servers/main/security/0"),
        (json!([{ "type": "secret-handshake" }]), "/servers/main/security/0"),
    ] {
        let mut document = document("ws", &json!({ "channels": {} }));
        document["servers"]["main"]["security"] = security;
        assert_eq!(invalid_pointer(&document), pointer);
    }
}

#[test]
fn the_security_of_an_operation_that_is_left_out_applies_to_its_channel() {
    let mut document = document("https", &json!({ "channels": { "feed": channel("/feed") } }));
    document["components"] = json!({ "securitySchemes": {
        "key": { "type": "httpApiKey", "in": "header", "name": "X-Key" },
        "login": { "type": "http", "scheme": "basic" },
        "token": { "type": "http", "scheme": "bearer" }
    } });
    let uses = |scheme: &str| json!([{ "$ref": format!("#/components/securitySchemes/{scheme}") }]);
    let feed = json!({ "$ref": "#/channels/feed" });
    document["operations"] = json!({
        "publish": { "action": "send", "channel": feed },
        "subscribe": { "action": "receive", "channel": feed, "security": uses("token") }
    });
    let requirement = |schemes: &[&str]| SecurityRequirement {
        schemes: schemes
            .iter()
            .map(|scheme| SchemeUse {
                scheme: (*scheme).to_owned(),
                scopes: Vec::new(),
            })
            .collect(),
    };
    let parsed = parse(&document);
    assert_eq!(stream(&parsed, "feed").security, [requirement(&["token"])]);
    assert_eq!(stream(&parsed, "feed").operations.len(), 1);
    assert_eq!(found(&parsed), [(DiagnosticKind::Unsupported, "/operations/subscribe")]);

    // A client needs what the server asks for and what the operation asks for.
    document["servers"]["main"]["security"] = uses("key");
    assert_eq!(
        stream(&parse(&document), "feed").security,
        [requirement(&["key", "token"])]
    );

    document["operations"]["tail"] = json!({ "action": "receive", "channel": feed, "security": uses("token") });
    assert_eq!(
        stream(&parse(&document), "feed").security,
        [requirement(&["key", "token"])]
    );
    document["operations"]["tail"]["security"] = uses("login");
    assert_eq!(invalid_pointer(&document), "/operations/tail");

    document["operations"]["tail"]["security"] = json!([{ "type": "secret-handshake" }]);
    assert_eq!(invalid_pointer(&document), "/operations/tail/security/0");
}

#[test]
fn an_operation_in_another_document_is_an_error() {
    let mut document = document("ws", &json!({ "channels": { "chat": channel("/chat") } }));
    document["operations"] = json!({ "onText": { "$ref": "other.yaml#/onText" } });
    assert_eq!(invalid_pointer(&document), "/operations/onText");
}

#[test]
fn references_to_another_document_are_reported_or_refused() {
    let mut document = document(
        "ws",
        &json!({ "channels": {
        "far": { "$ref": "other.yaml#/far" },
        "near": { "address": "/near", "messages": { "far": { "$ref": "other.yaml#/message" } } }
    } }),
    );
    let parsed = parse(&document);
    assert_eq!(parsed.api.streams.len(), 1);
    assert!(stream(&parsed, "near").messages.is_empty());
    assert_eq!(
        found(&parsed),
        [
            (DiagnosticKind::ExternalReference, "/channels/far"),
            (DiagnosticKind::ExternalReference, "/channels/near/messages/far"),
        ]
    );

    document["servers"]["main"] = json!({ "$ref": "other.yaml#/server" });
    assert_eq!(invalid_pointer(&document), "/servers/main");
}

#[test]
fn other_versions_are_refused() {
    for version in ["2.6.0", "3.1.0", "4.0.0", "3.01"] {
        let mut document = document("ws", &json!({}));
        document["asyncapi"] = json!(version);
        match error(&document) {
            CodegenError::UnsupportedSpecVersion(found) => assert_eq!(found, format!("AsyncAPI {version}")),
            other => panic!("{version}: {other}"),
        }
    }
    assert_eq!(
        parse(&document("ws", &json!({}))).api.source.format,
        SpecFormat::AsyncApi
    );
}

#[test]
fn the_documents_of_the_guide_are_read_completely() {
    let chat = asyncapi::parse(&repository_file("schemas/chat-service.asyncapi.yaml")).expect("a valid document");
    let room = stream(&chat, "chat");
    assert_eq!(room.transport, StreamTransport::WebSocket);
    assert_eq!((room.messages.len(), room.operations.len()), (12, 12));
    // The document describes the client.
    assert_eq!(
        names(room, StreamAction::Send),
        ["chatMessage", "typingIndicator", "presenceRequest"]
    );

    let events = asyncapi::parse(&repository_file("schemas/events-stream.asyncapi.yaml")).expect("a valid document");
    let feed = stream(&events, "events");
    assert_eq!(feed.transport, StreamTransport::ServerSentEvents);
    assert_eq!((feed.messages.len(), feed.operations.len()), (6, 6));
    assert!(
        found(&events).contains(&(DiagnosticKind::Unsupported, "/operations/subscribeToEvents")),
        "{:?}",
        events.diagnostics
    );
}
