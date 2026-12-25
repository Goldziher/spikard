use super::message::{CloseReason, WebSocketPayload, WebSocketSendError};
use super::runtime::{check_message, handler_failed, loggable_socket_error, refuse_handshake};
use super::sender::WebSocketSender;
use crate::asyncapi::{AsyncApiError, ChannelSchemas};
use crate::connection::ConnectionId;
use crate::error::Error;
use axum::extract::{FromRequestParts, WebSocketUpgrade};
use axum::http::{Request, header};
use bytes::Bytes;
use serde_json::{Value, json};
use spikard_core::{ConnectionClosed, ProblemFieldError, SchemaValidator};
use std::time::Duration;

fn text(message: &Value) -> WebSocketPayload {
    WebSocketPayload::Text(message.to_string())
}

/// The schemas of a channel that checks the messages of the client only.
fn inbound(schema: &Value) -> ChannelSchemas {
    ChannelSchemas::new(Some(schema), None).expect("valid schema")
}

#[tokio::test]
async fn a_request_that_is_not_a_handshake_gets_a_problem() {
    let bad_request = "bad_request";
    let cases = [
        (Request::get("/ws").body(()).unwrap(), 400, bad_request),
        (Request::post("/ws").body(()).unwrap(), 405, "method_not_allowed"),
        (
            Request::get("/ws")
                .header(header::CONNECTION, "upgrade")
                .header(header::UPGRADE, "websocket")
                .header(header::SEC_WEBSOCKET_VERSION, "13")
                .header(header::SEC_WEBSOCKET_KEY, "dGhlIHNhbXBsZSBub25jZQ==")
                .body(())
                .unwrap(),
            426,
            bad_request,
        ),
    ];

    for (request, status, code) in cases {
        let (mut parts, ()) = request.into_parts();
        let rejection = WebSocketUpgrade::from_request_parts(&mut parts, &())
            .await
            .expect_err("not a handshake");
        let mut response = refuse_handshake(&rejection);
        let body = std::mem::take(response.body_mut());
        let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
        let problem: Value = serde_json::from_slice(&bytes).unwrap();

        assert_eq!(response.status().as_u16(), status);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            spikard_core::problem::CONTENT_TYPE_PROBLEM_JSON
        );
        assert_eq!(problem["status"], status);
        assert_eq!(problem["code"], code);
        if status == 405 {
            assert_eq!(response.headers()[header::ALLOW], "GET");
        }
    }
}

#[test]
fn an_invalid_message_lists_each_failure_without_its_value() {
    let schemas = inbound(&json!({
        "type": "object",
        "properties": {
            "type": { "const": "chat" },
            "channel": { "type": "string" },
            "tags": { "type": "array", "minItems": 2 },
            "user": { "type": "object", "properties": { "a/b": { "minLength": 3 } } }
        },
        "required": ["channel"],
        "additionalProperties": false
    }));
    let message = json!({
        "type": "SENTINEL minLength",
        "tags": ["SENTINEL"],
        "user": { "a/b": "hi" },
        "other": "SENTINEL",
        "second": "SENTINEL"
    });

    let error = check_message(Some(&schemas), &text(&message)).expect_err("the message is invalid");
    let problem = serde_json::to_value(error.to_problem()).unwrap();
    let mut failures = problem["errors"].as_array().unwrap().clone();
    failures.sort_by_key(|failure| failure["loc"].to_string());

    assert_eq!(problem["code"], "validation_error");
    assert_eq!(problem["status"], 422);
    assert_eq!(
        Value::Array(failures),
        json!([
            { "type": "missing", "loc": ["body", "channel"], "msg": "Field required" },
            {
                "type": "validation_error",
                "loc": ["body", "other"],
                "msg": "Additional properties are not allowed",
                "ctx": { "additional_properties": false, "unexpected_field": "other" }
            },
            {
                "type": "validation_error",
                "loc": ["body", "second"],
                "msg": "Additional properties are not allowed",
                "ctx": { "additional_properties": false, "unexpected_field": "second" }
            },
            {
                "type": "too_short",
                "loc": ["body", "tags"],
                "msg": "List should have at least 2 item after validation",
                "ctx": { "min_length": 2 }
            },
            { "type": "validation_error", "loc": ["body", "type"], "msg": "\"chat\" was expected" },
            {
                "type": "string_too_short",
                "loc": ["body", "user", "a/b"],
                "msg": "String should have at least 3 characters",
                "ctx": { "min_length": 3 }
            }
        ])
    );
    assert!(!problem.to_string().contains("SENTINEL"), "{problem}");
    assert!(!problem.to_string().contains("\"hi\""), "{problem}");
    assert!(check_message(Some(&schemas), &text(&json!({ "channel": "chat" }))).is_ok());
}

#[test]
fn a_message_failure_reads_like_that_of_a_request_body() {
    for (rule, value) in [
        (json!({ "minLength": 3 }), json!("ab")),
        (json!({ "maxLength": 3 }), json!("abcd")),
        (json!({ "minimum": 3 }), json!(2)),
        (json!({ "exclusiveMinimum": 3 }), json!(3)),
        (json!({ "maximum": 3 }), json!(4)),
        (json!({ "exclusiveMaximum": 3 }), json!(3)),
        (json!({ "enum": ["a", "b", "c"] }), json!("d")),
        (json!({ "pattern": "^a+$" }), json!("b")),
        (json!({ "type": "array", "minItems": 2 }), json!([1])),
        (json!({ "type": "array", "maxItems": 1 }), json!([1, 2])),
        (json!({ "type": "string" }), json!(1)),
        (json!({ "type": "integer" }), json!("x")),
        (json!({ "type": "number" }), json!("x")),
        (json!({ "type": "boolean" }), json!("x")),
        (json!({ "type": "object" }), json!("x")),
        (json!({ "type": "string", "format": "email" }), json!("x")),
        (json!({ "type": "string", "format": "uuid" }), json!("x")),
        (json!({ "type": "string", "format": "date-time" }), json!("x")),
        (json!({ "type": "string", "format": "date" }), json!("x")),
    ] {
        let schema = json!({ "type": "object", "properties": { "field": rule } });
        let message = json!({ "field": value });
        let validator = SchemaValidator::new(schema.clone()).unwrap();
        let body_failures: Vec<ProblemFieldError> = validator
            .validate(&message)
            .expect_err("the body is invalid")
            .errors
            .into_iter()
            .map(|detail| ProblemFieldError {
                input: None,
                ..ProblemFieldError::from(detail)
            })
            .collect();

        let Err(Error::Validation { errors }) = check_message(Some(&inbound(&schema)), &text(&message)) else {
            panic!("expected a validation error for {schema}");
        };

        assert_eq!(errors.len(), 1, "{schema}");
        assert_eq!(errors, body_failures, "{schema}");
    }
}

#[test]
fn a_failure_without_a_condition_of_its_own_masks_the_value() {
    for (schema, message, msg) in [
        (
            json!({ "propertyNames": { "maxLength": 3 } }),
            json!({ "SENTINEL": 1 }),
            "value is longer than 3 characters",
        ),
        (
            json!({ "uniqueItems": true }),
            json!(["SENTINEL", "SENTINEL"]),
            "value has non-unique elements",
        ),
        (
            json!({ "type": ["string", "null"] }),
            json!({ "SENTINEL": 1 }),
            "Input should be a valid null or string",
        ),
    ] {
        let Err(Error::Validation { errors }) = check_message(Some(&inbound(&schema)), &text(&message)) else {
            panic!("expected a validation error for {schema}");
        };

        assert_eq!(errors.len(), 1, "{schema}");
        assert_eq!(errors[0].msg, msg, "{schema}");
        assert_eq!(errors[0].loc, ["body"], "{schema}");
    }
}

#[test]
fn the_answer_to_a_message_with_many_failures_is_short() {
    let schemas = inbound(&json!({ "type": "array", "items": { "type": "string" } }));
    let message = WebSocketPayload::Text(format!("[1{}]", ",1".repeat(500_000)));

    let problem = check_message(Some(&schemas), &message)
        .expect_err("the items are not strings")
        .to_problem();

    assert_eq!(problem.errors.len(), 100);
    let answer = problem.to_json().expect("a problem document");
    assert!(answer.len() < 32 * 1024, "{} bytes", answer.len());
}

#[test]
fn a_catastrophic_pattern_checks_an_adversarial_message_in_bounded_time() {
    let (sender, receiver) = std::sync::mpsc::channel();
    // On its own thread, so a hang fails the test instead of blocking it. ~keep
    std::thread::spawn(move || {
        let schemas = inbound(&json!({ "type": "string", "pattern": "^(a+)+$" }));
        let message = text(&Value::String("a".repeat(100_000) + "!"));
        sender.send(check_message(Some(&schemas), &message).is_err())
    });

    let refused = receiver
        .recv_timeout(Duration::from_secs(20))
        .expect("the check panicked or exceeded the time limit");
    assert!(refused);
}

#[test]
fn a_schema_that_cannot_be_compiled_is_refused_when_the_route_is_described() {
    for schema in [
        // This pattern needs backtracking. ~keep
        json!({ "type": "string", "pattern": r"^(a+)+\1$" }),
        json!({ "type": "not_a_real_type" }),
    ] {
        for (direction, result) in [
            ("inbound", ChannelSchemas::new(Some(&schema), None)),
            ("outbound", ChannelSchemas::new(None, Some(&schema))),
        ] {
            let error = result.expect_err(direction);
            assert!(
                matches!(&error, AsyncApiError::InvalidSchema { message, .. } if message == direction),
                "{direction}: {error}"
            );
        }
    }
}

/// A schema with messages that match it and messages that do not.
type SchemaCase = (Value, Vec<Value>, Vec<Value>);

fn object_cases() -> Vec<SchemaCase> {
    let nested = json!({
        "type": "object",
        "properties": {
            "user": {
                "type": "object",
                "properties": { "id": { "type": "integer" }, "name": { "type": "string" } },
                "required": ["id", "name"]
            },
            "action": { "type": "string" }
        },
        "required": ["user", "action"]
    });
    let list = json!({
        "type": "object",
        "properties": {
            "success": { "type": "boolean" },
            "items": { "type": "array", "items": { "type": "integer" }, "minItems": 1 }
        },
        "required": ["success", "items"]
    });
    let nullable = json!({
        "type": "object",
        "properties": { "optional": { "type": ["string", "null"] }, "required": { "type": "string" } },
        "required": ["required"]
    });
    vec![
        (
            nested,
            vec![json!({ "user": { "id": 123, "name": "Alice" }, "action": "create" })],
            vec![
                json!({ "user": { "id": "123", "name": "Bob" }, "action": "create" }),
                json!({ "user": { "id": 123 }, "action": "create" }),
                json!({ "action": "create" }),
                json!({ "other": "value" }),
            ],
        ),
        (
            list,
            vec![
                json!({ "success": true, "items": [1, 2, 3] }),
                json!({ "success": true, "items": (0..10_000).collect::<Vec<i32>>() }),
            ],
            vec![
                json!({ "success": true, "items": [] }),
                json!({ "success": true, "items": [1, "two", 3] }),
                json!({ "success": true, "items": "not an array" }),
                json!({ "success": true }),
                json!([1, 2, 3]),
            ],
        ),
        (
            nullable,
            vec![
                json!({ "optional": null, "required": "value" }),
                json!({ "required": "value" }),
            ],
            vec![json!({ "required": null })],
        ),
    ]
}

fn rule_cases() -> Vec<SchemaCase> {
    let property = |rule: Value| json!({ "type": "object", "properties": { "field": rule }, "required": ["field"] });
    let requires = |name: &str, rule: Value| json!({ "properties": { name: rule }, "required": [name] });
    vec![
        (
            property(json!({ "enum": ["pending", "active"] })),
            vec![json!({ "field": "active" })],
            vec![json!({ "field": "unknown" })],
        ),
        (
            property(json!({ "type": "integer", "minimum": 0, "maximum": 150 })),
            vec![json!({ "field": 0 }), json!({ "field": 150 })],
            vec![json!({ "field": -1 }), json!({ "field": 151 })],
        ),
        (
            property(json!({ "type": "string", "minLength": 3, "maxLength": 5 })),
            vec![json!({ "field": "abc" }), json!({ "field": "abcde" })],
            vec![json!({ "field": "ab" }), json!({ "field": "abcdef" })],
        ),
        (
            property(json!({ "type": "string", "pattern": "^[a-z]+@[a-z]+\\.[a-z]{2,}$" })),
            vec![json!({ "field": "user@example.com" })],
            vec![
                json!({ "field": "user@example" }),
                json!({ "field": "userexample.com" }),
            ],
        ),
        (
            property(json!({ "type": ["string", "integer"] })),
            vec![json!({ "field": "text" }), json!({ "field": 42 })],
            vec![json!({ "field": true })],
        ),
        (
            json!({ "type": "object", "properties": { "name": {} }, "additionalProperties": false }),
            vec![json!({ "name": "Alice" })],
            vec![json!({ "name": "Bob", "age": 30 })],
        ),
        (
            json!({ "oneOf": [requires("type", json!({ "const": "text" })), requires("type", json!({ "const": "number" }))] }),
            vec![json!({ "type": "text" }), json!({ "type": "number" })],
            vec![json!({ "type": "unknown" })],
        ),
        (
            json!({ "allOf": [requires("a", json!({ "type": "string" })), requires("b", json!({ "type": "integer" }))] }),
            vec![json!({ "a": "text", "b": 42 })],
            vec![json!({ "a": "text" })],
        ),
        (
            json!({ "type": "object", "properties": { "status": { "type": "string", "default": "pending" } } }),
            vec![json!({})],
            vec![json!({ "status": 1 })],
        ),
    ]
}

#[test]
fn a_message_is_checked_against_the_schema_of_the_route() {
    for (schema, valid, invalid) in object_cases().into_iter().chain(rule_cases()) {
        let schemas = inbound(&schema);
        for message in valid {
            assert!(check_message(Some(&schemas), &text(&message)).is_ok(), "{schema}");
        }
        for message in invalid {
            let error = check_message(Some(&schemas), &text(&message)).expect_err("the message is invalid");
            assert_eq!(error.status().as_u16(), 422, "{schema}: {message}");
        }
    }
}

#[test]
fn a_route_for_json_refuses_binary_messages_and_text_that_is_not_json() {
    let invalid = WebSocketPayload::Text("{ SENTINEL".to_string());
    let binary = WebSocketPayload::Binary(Bytes::from_static(b"{}"));

    for (message, detail) in [
        (invalid, "Invalid JSON in WebSocket message"),
        (binary, "The WebSocket accepts JSON text messages only"),
    ] {
        let problem = check_message(None, &message).expect_err(detail).to_problem();

        assert_eq!(problem.status, 400);
        assert_eq!(problem.code, "bad_request");
        assert_eq!(problem.detail.as_deref(), Some(detail));
    }
    assert!(check_message(None, &text(&json!([1, "two", null]))).is_ok());
}

#[tokio::test]
async fn only_an_error_of_the_own_closed_connection_is_not_a_failure() {
    let closed_elsewhere = || Error::internal(WebSocketSendError::Closed(ConnectionClosed));
    let (sender, queue) = WebSocketSender::channel(ConnectionId::next(), 1, None);

    // The sender of another connection is closed, not this one. ~keep
    assert_eq!(handler_failed(&closed_elsewhere(), &sender), CloseReason::HandlerFailed);

    drop(queue);
    assert_eq!(handler_failed(&closed_elsewhere(), &sender), CloseReason::Dropped);
    let not_queued = sender.try_send(text(&json!(1))).expect_err("a closed connection");
    for error in [Error::internal(ConnectionClosed), Error::internal(not_queued)] {
        assert_eq!(handler_failed(&error, &sender), CloseReason::Dropped);
    }
    assert_eq!(
        handler_failed(&Error::internal("no database"), &sender),
        CloseReason::HandlerFailed
    );
}

#[test]
fn loggable_socket_error_drops_only_the_utf8_detail() {
    let utf8 = axum::Error::new("UTF-8 encoding error: SENTINEL");
    let capacity = axum::Error::new("Space limit exceeded: Message too long: 9 > 8");

    assert_eq!(loggable_socket_error(&utf8), "UTF-8 encoding error");
    assert_eq!(
        loggable_socket_error(&capacity),
        "Space limit exceeded: Message too long: 9 > 8"
    );
}
