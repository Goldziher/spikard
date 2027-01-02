//! Integration tests for `AsyncAPI` HTTP endpoints
//!
//! Covers:
//! - POST /asyncapi/parse   — valid spec → 200; bad spec → 400 `ProblemDetails`
//! - POST /asyncapi/validate — valid payload → {"valid":true}; bad payload → {"valid":false, "errors":[…]}
//! - GET  /asyncapi.json    — registered spec → 200; unregistered → 404
//! - which of these routes a config registers

#[path = "common/problems.rs"]
mod problems;

use axum::http::StatusCode;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{AsyncApiConfig, ServerConfig, validate_message};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

/// Far above what a linear pattern engine needs in a debug build, far below what a backtracking one does.
const TIME_LIMIT: Duration = Duration::from_secs(20);

fn build_server(asyncapi: Option<AsyncApiConfig>) -> axum_test::TestServer {
    let config = ServerConfig {
        asyncapi,
        ..ServerConfig::default()
    };
    let router = build_router_with_handlers_and_config(vec![], config, vec![]).expect("router built");
    problems::server(router)
}

fn build_server_with_asyncapi(spec: Option<Value>) -> axum_test::TestServer {
    build_server(Some(AsyncApiConfig {
        enabled: true,
        spec,
        enable_dev_endpoints: true,
    }))
}

fn spec_with_code_pattern(pattern: &str) -> Value {
    json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Coupon API", "version": "1.0.0" },
        "channels": {
            "coupons": {
                "address": "coupons",
                "messages": {
                    "Redeem": {
                        "payload": {
                            "type": "object",
                            "properties": { "code": { "type": "string", "pattern": pattern } }
                        }
                    }
                }
            }
        },
        "operations": {},
        "components": {}
    })
}

fn minimal_valid_spec() -> Value {
    json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Chat API", "version": "1.0.0" },
        "channels": {
            "chat": {
                "address": "/chat",
                "messages": {
                    "ChatMessage": {
                        "payload": {
                            "type": "object",
                            "properties": {
                                "text": { "type": "string" },
                                "user_id": { "type": "string" }
                            },
                            "required": ["text", "user_id"]
                        }
                    }
                }
            }
        },
        "operations": {
            "sendChat": {
                "action": "send",
                "channel": { "$ref": "#/channels/chat" }
            }
        },
        "components": {}
    })
}

fn order_api_spec() -> Value {
    json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Order API", "version": "1.0.0" },
        "channels": {
            "orders/new": {
                "address": "orders/new",
                "messages": {
                    "NewOrder": {
                        "payload": {
                            "type": "object",
                            "properties": {
                                "order_id": { "type": "string" },
                                "amount": { "type": "number" },
                                "currency": { "type": "string" }
                            },
                            "required": ["order_id", "amount", "currency"]
                        }
                    }
                }
            }
        },
        "operations": {},
        "components": {}
    })
}

#[tokio::test]
async fn post_asyncapi_parse_valid_spec_returns_200_with_structured_result() {
    let server = build_server_with_asyncapi(None);
    let spec = minimal_valid_spec();

    let response = server.post("/asyncapi/parse").json(&spec).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["spec_version"], "3.0.0");
    assert_eq!(body["title"], "Chat API");
    assert_eq!(body["api_version"], "1.0.0");
    let channels = body["channels"].as_array().expect("channels array");
    assert_eq!(channels.len(), 1);
    assert_eq!(channels[0]["name"], "chat");
    let operations = body["operations"].as_array().expect("operations array");
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0]["name"], "sendChat");
    assert_eq!(operations[0]["action"], "send");
}

#[tokio::test]
async fn post_asyncapi_parse_missing_asyncapi_field_returns_400_problem_details() {
    let server = build_server_with_asyncapi(None);
    let spec = json!({
        "info": { "title": "No version field", "version": "1.0.0" },
        "channels": {}
    });

    let response = server.post("/asyncapi/parse").json(&spec).await;

    assert_eq!(response.status_code(), StatusCode::BAD_REQUEST);
    let body: Value = response.json();
    assert_eq!(body["status"], 400);
    let detail = body["detail"].as_str().expect("detail string");
    assert!(
        detail.contains("asyncapi") || detail.contains("parse"),
        "Unexpected detail: {detail}"
    );
}

#[tokio::test]
async fn post_asyncapi_parse_unsupported_version_returns_400() {
    let server = build_server_with_asyncapi(None);
    let spec = json!({
        "asyncapi": "2.0.0",
        "info": { "title": "Old API", "version": "1.0.0" },
        "channels": {}
    });

    let response = server.post("/asyncapi/parse").json(&spec).await;

    assert_eq!(response.status_code(), StatusCode::BAD_REQUEST);
    let body: Value = response.json();
    let detail = body["detail"].as_str().expect("detail string");
    assert!(
        detail.contains("2.0.0") || detail.contains("unsupported"),
        "Unexpected detail: {detail}"
    );
}

#[tokio::test]
async fn post_asyncapi_parse_multi_channel_spec_returns_all_channels() {
    let server = build_server_with_asyncapi(None);
    let spec = json!({
        "asyncapi": "3.0.0",
        "info": { "title": "Multi-Channel API", "version": "1.0.0" },
        "channels": {
            "chat/messages": {
                "address": "chat/messages",
                "messages": {
                    "ChatMessage": { "$ref": "#/components/messages/ChatMessage" }
                }
            },
            "user/events": {
                "address": "user/events",
                "messages": {
                    "UserEvent": { "$ref": "#/components/messages/UserEvent" }
                }
            }
        },
        "operations": {},
        "components": {
            "messages": {
                "ChatMessage": {
                    "payload": { "type": "object", "properties": { "text": { "type": "string" } } }
                },
                "UserEvent": {
                    "payload": { "type": "object", "properties": { "event": { "type": "string" } } }
                }
            }
        }
    });

    let response = server.post("/asyncapi/parse").json(&spec).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    let channels = body["channels"].as_array().expect("channels array");
    assert_eq!(channels.len(), 2);
    let names: Vec<&str> = channels
        .iter()
        .map(|c| c["name"].as_str().expect("channel name"))
        .collect();
    assert!(names.contains(&"chat/messages"), "Missing chat/messages");
    assert!(names.contains(&"user/events"), "Missing user/events");
}

#[tokio::test]
async fn post_asyncapi_parse_summary_fields_fixture() {
    let server = build_server_with_asyncapi(None);
    let spec = json!({
        "asyncapi": "3.0.0",
        "info": {
            "title": "Inventory Service",
            "version": "3.2.1"
        },
        "channels": {
            "inventory/updates": {
                "address": "inventory/updates",
                "messages": {
                    "InventoryUpdate": { "payload": { "type": "object" } }
                }
            }
        },
        "operations": {},
        "components": {}
    });

    let response = server.post("/asyncapi/parse").json(&spec).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["spec_version"], "3.0.0");
    assert_eq!(body["title"], "Inventory Service");
    assert_eq!(body["api_version"], "3.2.1");
    assert_eq!(body["channels"].as_array().map(std::vec::Vec::len), Some(1));
}

#[tokio::test]
async fn post_asyncapi_validate_valid_payload_returns_valid_true() {
    let server = build_server_with_asyncapi(None);
    let request_body = json!({
        "spec": order_api_spec(),
        "channel": "orders/new",
        "message": "NewOrder",
        "payload": {
            "order_id": "ORD-001",
            "amount": 99.99,
            "currency": "USD"
        }
    });

    let response = server.post("/asyncapi/validate").json(&request_body).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["valid"], true);
}

#[tokio::test]
async fn post_asyncapi_validate_missing_required_fields_returns_valid_false_with_errors() {
    let server = build_server_with_asyncapi(None);
    let request_body = json!({
        "spec": order_api_spec(),
        "channel": "orders/new",
        "message": "NewOrder",
        "payload": {
            "order_id": "ORD-002"
        }
    });

    let response = server.post("/asyncapi/validate").json(&request_body).await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["valid"], false);
    let errors = body["errors"].as_array().expect("errors array");
    assert!(
        !errors.is_empty(),
        "Expected validation errors for missing required fields"
    );
}

#[tokio::test]
async fn post_asyncapi_validate_unknown_channel_returns_400() {
    let server = build_server_with_asyncapi(None);
    let request_body = json!({
        "spec": order_api_spec(),
        "channel": "nonexistent_channel",
        "message": "NewOrder",
        "payload": { "order_id": "ORD-001", "amount": 99.99, "currency": "USD" }
    });

    let response = server.post("/asyncapi/validate").json(&request_body).await;

    assert_eq!(response.status_code(), StatusCode::BAD_REQUEST);
    let body: Value = response.json();
    assert_eq!(body["status"], 400);
}

#[tokio::test]
async fn get_asyncapi_json_returns_registered_spec() {
    let spec = minimal_valid_spec();
    let server = build_server_with_asyncapi(Some(spec.clone()));

    let response = server.get("/asyncapi.json").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["asyncapi"], "3.0.0");
    assert_eq!(body["info"]["title"], "Chat API");
}

#[tokio::test]
async fn get_asyncapi_json_without_registered_spec_returns_404_problem_details() {
    let server = build_server_with_asyncapi(None);

    let response = server.get("/asyncapi.json").await;

    assert_eq!(response.status_code(), StatusCode::NOT_FOUND);
    let body: Value = response.json();
    assert_eq!(body["status"], 404);
}

#[tokio::test]
async fn get_asyncapi_json_using_with_asyncapi_spec_builder_method() {
    let spec = minimal_valid_spec();
    let config = ServerConfig::builder()
        .with_asyncapi_spec(spec.clone())
        .build()
        .expect("config should build");
    let router = build_router_with_handlers_and_config(vec![], config, vec![]).expect("router built");
    let server = problems::server(router);

    let response = server.get("/asyncapi.json").await;

    assert_eq!(response.status_code(), StatusCode::OK);
    let body: Value = response.json();
    assert_eq!(body["info"]["title"], "Chat API");
}

#[tokio::test]
async fn the_development_endpoints_need_their_own_opt_in() {
    let spec_only = AsyncApiConfig {
        enabled: true,
        spec: Some(minimal_valid_spec()),
        ..AsyncApiConfig::default()
    };
    let dev_endpoints_only = AsyncApiConfig {
        enable_dev_endpoints: true,
        ..AsyncApiConfig::default()
    };
    let cases = [
        (None, 404, 404),
        (Some(AsyncApiConfig::default()), 404, 404),
        (Some(dev_endpoints_only), 404, 404),
        (Some(spec_only.clone()), 200, 404),
        (
            Some(AsyncApiConfig {
                enable_dev_endpoints: true,
                ..spec_only
            }),
            200,
            200,
        ),
    ];
    let validate_request = json!({
        "spec": order_api_spec(),
        "channel": "orders/new",
        "message": "NewOrder",
        "payload": {}
    });

    for (config, spec_status, dev_status) in cases {
        let label = format!("{config:?}");
        let server = build_server(config);

        let spec = server.get("/asyncapi.json").await;
        let parse = server.post("/asyncapi/parse").json(&minimal_valid_spec()).await;
        let validate = server.post("/asyncapi/validate").json(&validate_request).await;

        assert_eq!(spec.status_code().as_u16(), spec_status, "{label}");
        assert_eq!(parse.status_code().as_u16(), dev_status, "{label}");
        assert_eq!(validate.status_code().as_u16(), dev_status, "{label}");
    }
}

#[test]
fn a_config_written_before_the_development_switch_leaves_it_off() {
    let config: AsyncApiConfig = serde_json::from_value(json!({ "enabled": true, "spec": null })).expect("a config");

    assert!(config.enabled);
    assert!(!config.enable_dev_endpoints);
}

#[test]
fn a_catastrophic_pattern_validates_an_adversarial_message_in_bounded_time() {
    let (sender, receiver) = mpsc::channel();
    // On its own thread, so a hang fails the test instead of blocking it. ~keep
    thread::spawn(move || {
        let payload = json!({ "code": "a".repeat(100_000) + "!" });
        sender.send(validate_message(
            &spec_with_code_pattern("^(a+)+$"),
            "coupons",
            "Redeem",
            &payload,
        ))
    });

    let (valid, errors) = receiver
        .recv_timeout(TIME_LIMIT)
        .expect("the validation panicked or exceeded the time limit")
        .expect("the pattern needs no backtracking");
    assert!(!valid);
    assert_eq!(errors.len(), 1);
}

#[tokio::test]
async fn post_asyncapi_validate_refuses_a_pattern_that_needs_backtracking() {
    let server = build_server_with_asyncapi(None);

    for pattern in [r"^(a+)+\1$", "^(?!b)(a+)+$"] {
        let request_body = json!({
            "spec": spec_with_code_pattern(pattern),
            "channel": "coupons",
            "message": "Redeem",
            "payload": { "code": "aaaa" }
        });

        let response = server.post("/asyncapi/validate").json(&request_body).await;

        assert_eq!(response.status_code(), StatusCode::BAD_REQUEST, "{pattern}");
        let body: Value = response.json();
        let detail = body["detail"].as_str().expect("detail string");
        assert!(detail.contains("regex"), "{pattern}: {detail}");
    }
}

#[tokio::test]
async fn post_asyncapi_validate_agrees_with_the_message_fixtures() {
    let server = build_server_with_asyncapi(None);
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../fixtures/asyncapi.json")).expect("the fixtures are JSON");
    let mut verdicts = Vec::new();

    for fixture in &fixtures {
        let asyncapi = &fixture["asyncapi"];
        if asyncapi["validation"]["message"].is_null() {
            continue;
        }
        let mut request_body = asyncapi["validation"].clone();
        request_body["spec"] = asyncapi["spec"].clone();

        let response = server.post("/asyncapi/validate").json(&request_body).await;

        assert_eq!(response.status_code(), StatusCode::OK, "{}", fixture["id"]);
        let body: Value = response.json();
        assert_eq!(body["valid"], asyncapi["expected"]["valid"], "{}", fixture["id"]);
        verdicts.push(body["valid"] == true);
    }

    assert_eq!(verdicts, [true, false, false]);
}
