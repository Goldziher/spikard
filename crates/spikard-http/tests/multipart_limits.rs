//! Limits for `multipart/form-data` bodies, and the rule that the declared content type alone decides
//! how a body is parsed.
//!
//! The server parses multipart in two places: a middleware on routes with a request schema or file
//! parameters, and the validating handler on every other route. Each limit is tested on both.

mod common;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use spikard_http::__private::build_router_with_handlers_and_config;
use spikard_http::{
    CONTENT_TYPE_PROBLEM_JSON, Handler, HandlerResult, HttpResponse, MultipartConfig, RequestData, Route,
    RouteMetadata, SchemaRegistry, ServerConfig,
};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use tower::ServiceExt;

const PATH: &str = "/uploads";
const BOUNDARY: &str = "spikard-boundary";
const KIB: usize = 1024;
const MIB: usize = 1024 * KIB;

/// Which of the two parsers a route uses.
#[derive(Debug, Clone, Copy)]
enum Parser {
    Middleware,
    Handler,
}

const PARSERS: [Parser; 2] = [Parser::Middleware, Parser::Handler];

/// Answers with the size of the parsed body, so that a test can tell a parsed body from a raw one
/// without a response as large as the upload.
struct DescribeBody;

impl Handler for DescribeBody {
    fn call(&self, request_data: RequestData) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>> {
        Box::pin(async move {
            // ~keep A body that the server parsed is in `json()` whatever its content type; any other is an error there.
            let fields = request_data
                .json()
                .ok()
                .and_then(Value::as_object)
                .map(serde_json::Map::len);
            Ok(HttpResponse::json(json!({ "handler": "reached", "fields": fields })))
        })
    }
}

fn metadata(parser: Parser, multipart: Option<MultipartConfig>) -> RouteMetadata {
    RouteMetadata {
        method: "POST".to_string(),
        path: PATH.to_string(),
        handler_name: "describe_body".to_string(),
        file_params: match parser {
            Parser::Middleware => Some(json!({})),
            Parser::Handler => None,
        },
        multipart,
        ..RouteMetadata::default()
    }
}

/// Send a request to a server that limits the parts of a multipart body but not its total size.
async fn send(metadata: RouteMetadata, server: MultipartConfig, request: Request<Body>) -> (StatusCode, Value) {
    let config = ServerConfig {
        multipart: server,
        max_body_size: Some(0),
        ..ServerConfig::default()
    };
    send_to(config, metadata, request).await
}

async fn send_to(config: ServerConfig, metadata: RouteMetadata, request: Request<Body>) -> (StatusCode, Value) {
    let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("the route is valid");
    let router = build_router_with_handlers_and_config(vec![(route, Arc::new(DescribeBody))], config, Vec::new())
        .expect("the router builds");
    let response = common::problems::checked(router)
        .oneshot(request)
        .await
        .expect("the router answers");
    let status = response.status();
    if !status.is_success() {
        assert_eq!(response.headers()["content-type"], CONTENT_TYPE_PROBLEM_JSON);
    }
    let body = response.into_body().collect().await.expect("the body reads").to_bytes();
    (status, serde_json::from_slice(&body).expect("the body is JSON"))
}

fn post(content_type: &str, body: String) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(PATH)
        .header("content-type", content_type)
        .body(Body::from(body))
        .expect("the request is valid")
}

fn multipart(parts: &[String]) -> Request<Body> {
    let delimiter = format!("--{BOUNDARY}");
    let mut body = String::new();
    for part in parts {
        body.extend([delimiter.as_str(), "\r\n", part.as_str(), "\r\n"]);
    }
    body.extend([delimiter.as_str(), "--\r\n"]);
    post(&format!("multipart/form-data; boundary={BOUNDARY}"), body)
}

fn field(name: &str, size: usize) -> String {
    format!(
        "Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{}",
        "x".repeat(size)
    )
}

fn file(filename: &str, size: usize) -> String {
    format!(
        "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
         Content-Type: text/plain\r\n\r\n{}",
        "x".repeat(size)
    )
}

/// `count` text fields with different names.
fn fields(count: usize) -> Vec<String> {
    (0..count).map(|index| field(&format!("field_{index}"), 1)).collect()
}

/// Check that a body at the limit reaches the handler and that a body over it gets `status` and `code`,
/// in both parsers.
async fn assert_limit(
    server: MultipartConfig,
    route: Option<MultipartConfig>,
    (at_limit, over_limit): (&[String], &[String]),
    (status, code): (StatusCode, &str),
) {
    for parser in PARSERS {
        let (accepted, body) = send(metadata(parser, route), server, multipart(at_limit)).await;
        assert_eq!(accepted, StatusCode::OK, "{parser:?} at the limit: {body}");
        assert_eq!(body["fields"], at_limit.len(), "{parser:?}");

        let (rejected, body) = send(metadata(parser, route), server, multipart(over_limit)).await;
        assert_eq!(rejected, status, "{parser:?} over the limit: {body}");
        assert_eq!(body["status"], status.as_u16(), "{parser:?}");
        assert_eq!(body["code"], code, "{parser:?}");
    }
}

#[tokio::test]
async fn should_reject_more_than_100_parts_by_default() {
    assert_limit(
        MultipartConfig::default(),
        None,
        (&fields(100), &fields(101)),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_too_many_parts"),
    )
    .await;
}

#[tokio::test]
async fn should_reject_a_file_larger_than_10_mib_by_default() {
    assert_limit(
        MultipartConfig::default(),
        None,
        (&[file("a.txt", 10 * MIB)], &[file("a.txt", 10 * MIB + 1)]),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_part_too_large"),
    )
    .await;
}

#[tokio::test]
async fn should_reject_a_text_field_larger_than_1_mib_by_default() {
    assert_limit(
        MultipartConfig::default(),
        None,
        (&[field("bio", MIB)], &[field("bio", MIB + 1)]),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_field_too_large"),
    )
    .await;
}

#[tokio::test]
async fn should_reject_a_filename_longer_than_255_bytes_by_default() {
    assert_limit(
        MultipartConfig::default(),
        None,
        (&[file(&"a".repeat(255), 1)], &[file(&"a".repeat(256), 1)]),
        (StatusCode::BAD_REQUEST, "multipart_filename_too_long"),
    )
    .await;
}

#[tokio::test]
async fn should_count_the_bytes_of_a_filename_and_not_its_characters() {
    assert_limit(
        MultipartConfig {
            max_filename_length: Some(4),
            ..MultipartConfig::default()
        },
        None,
        (&[file("éé", 1)], &[file("ééé", 1)]),
        (StatusCode::BAD_REQUEST, "multipart_filename_too_long"),
    )
    .await;
}

#[tokio::test]
async fn should_let_a_route_tighten_the_limit_of_the_server() {
    let route = MultipartConfig {
        max_parts: Some(2),
        ..MultipartConfig::default()
    };
    assert_limit(
        MultipartConfig::default(),
        Some(route),
        (&fields(2), &fields(3)),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_too_many_parts"),
    )
    .await;
}

#[tokio::test]
async fn should_let_a_route_raise_the_limit_of_the_server() {
    let server = MultipartConfig {
        max_part_size: Some(8),
        ..MultipartConfig::default()
    };
    let route = MultipartConfig {
        max_part_size: Some(32),
        ..MultipartConfig::default()
    };
    assert_limit(
        server,
        Some(route),
        (&[file("a.txt", 32)], &[file("a.txt", 33)]),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_part_too_large"),
    )
    .await;
}

#[tokio::test]
async fn should_keep_the_limits_of_the_server_that_a_route_does_not_set() {
    let server = MultipartConfig {
        max_field_size: Some(8),
        ..MultipartConfig::default()
    };
    let route = MultipartConfig {
        max_parts: Some(2),
        ..MultipartConfig::default()
    };
    assert_limit(
        server,
        Some(route),
        (&[field("bio", 8)], &[field("bio", 9)]),
        (StatusCode::PAYLOAD_TOO_LARGE, "multipart_field_too_large"),
    )
    .await;
}

#[tokio::test]
async fn should_turn_a_limit_off_with_zero() {
    let unlimited = MultipartConfig {
        max_parts: Some(0),
        ..MultipartConfig::default()
    };
    for parser in PARSERS {
        let (status, body) = send(metadata(parser, None), unlimited, multipart(&fields(150))).await;
        assert_eq!((status, &body["fields"]), (StatusCode::OK, &json!(150)), "{parser:?}");
    }
}

#[test]
fn should_expose_the_default_limits_on_the_server_configuration() {
    assert_eq!(
        ServerConfig::default().multipart,
        MultipartConfig {
            max_parts: Some(100),
            max_part_size: Some(10_485_760),
            max_field_size: Some(1_048_576),
            max_filename_length: Some(255),
        }
    );
}

#[tokio::test]
async fn should_reject_a_body_over_the_default_body_limit_when_each_part_is_within_its_limit() {
    for parser in PARSERS {
        let accepted = multipart(&[file("a.txt", MIB / 3), file("b.txt", MIB / 3)]);
        let (status, body) = send_to(ServerConfig::default(), metadata(parser, None), accepted).await;
        assert_eq!(status, StatusCode::OK, "{parser:?}: {body}");

        let rejected = multipart(&[file("a.txt", 2 * MIB / 3), file("b.txt", 2 * MIB / 3)]);
        let (status, body) = send_to(ServerConfig::default(), metadata(parser, None), rejected).await;
        assert_payload_too_large(parser, status, &body, MIB);
    }
}

#[tokio::test]
async fn should_reject_a_declared_length_over_the_body_limit() {
    let config = ServerConfig {
        max_body_size: Some(KIB),
        ..ServerConfig::default()
    };
    for parser in PARSERS {
        let (mut parts, body) = multipart(&[field("bio", 2 * KIB)]).into_parts();
        let body = body.collect().await.expect("the body reads").to_bytes();
        parts.headers.insert("content-length", body.len().into());
        let request = Request::from_parts(parts, Body::from(body));

        let (status, body) = send_to(config.clone(), metadata(parser, None), request).await;
        assert_payload_too_large(parser, status, &body, KIB);
    }
}

#[tokio::test]
async fn should_let_the_body_limit_of_a_route_replace_the_one_of_the_server() {
    let config = ServerConfig {
        max_body_size: Some(KIB),
        ..ServerConfig::default()
    };
    for parser in PARSERS {
        let raised = RouteMetadata {
            body_limit: Some(4 * KIB),
            ..metadata(parser, None)
        };

        let within = multipart(&[field("bio", 2 * KIB)]);
        let (status, body) = send_to(config.clone(), raised.clone(), within).await;
        assert_eq!(status, StatusCode::OK, "{parser:?}: {body}");

        let over = multipart(&[field("bio", 5 * KIB)]);
        let (status, _) = send_to(config.clone(), raised, over).await;
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{parser:?}");
    }
}

fn assert_payload_too_large(parser: Parser, status: StatusCode, body: &Value, limit: usize) {
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE, "{parser:?}: {body}");
    assert_eq!(body["code"], "payload_too_large", "{parser:?}");
    assert_eq!(
        body["detail"],
        format!("The request body exceeds the limit of {limit} bytes"),
        "{parser:?}"
    );
}

#[tokio::test]
async fn should_not_parse_a_text_body_with_a_boundary_prefix_as_multipart() {
    let lookalikes = [
        "--not-a-boundary is how this note starts".to_string(),
        format!("--{BOUNDARY}\r\n{}\r\n--{BOUNDARY}--\r\n", field("bio", 1)),
    ];
    for parser in PARSERS {
        for text in &lookalikes {
            let request = post("text/plain", text.clone());
            let (status, body) = send(metadata(parser, None), MultipartConfig::default(), request).await;
            assert_eq!(status, StatusCode::OK, "{parser:?}: {body}");
            assert_eq!(body["fields"], Value::Null, "{parser:?} parsed {text:?}");
        }
    }
}

#[tokio::test]
async fn should_reject_a_json_body_with_a_boundary_prefix_as_invalid_json() {
    let text = format!("--{BOUNDARY}\r\n{}\r\n--{BOUNDARY}--\r\n", field("bio", 1));
    for request_schema in [None, Some(json!({ "type": "object" }))] {
        let metadata = RouteMetadata {
            request_schema,
            ..metadata(Parser::Handler, None)
        };
        let route = Route::from_metadata(metadata, &SchemaRegistry::new()).expect("the route is valid");
        let router = build_router_with_handlers_and_config(
            vec![(route, Arc::new(DescribeBody))],
            ServerConfig::default(),
            Vec::new(),
        )
        .expect("the router builds");

        let response = common::problems::checked(router)
            .oneshot(post("application/json", text.clone()))
            .await
            .expect("the router answers");

        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let body = response.into_body().collect().await.expect("the body reads").to_bytes();
        let body: Value = serde_json::from_slice(&body).expect("the body is JSON");
        assert_eq!(body["detail"], "Invalid JSON in request body");
    }
}

/// Send the request of a fixture to a route built from its handler and compare the answer.
async fn check_fixture(name: &str, http: &Value) {
    let handler = &http["handler"];
    let metadata = RouteMetadata {
        method: "POST".to_string(),
        path: handler["route"].as_str().expect("a route").to_string(),
        handler_name: "describe_body".to_string(),
        request_schema: handler.get("body_schema").cloned(),
        multipart: handler.pointer("/middleware/multipart").map(|config| {
            serde_json::from_value(config.clone()).unwrap_or_else(|error| panic!("{name}: invalid config: {error}"))
        }),
        ..RouteMetadata::default()
    };
    let request = Request::builder()
        .method("POST")
        .uri(http["request"]["path"].as_str().expect("a path"))
        .header(
            "content-type",
            http["request"]["headers"]["Content-Type"]
                .as_str()
                .expect("a content type"),
        )
        .body(Body::from(
            http["request"]["body"].as_str().expect("a body").to_string(),
        ))
        .expect("the request is valid");

    let (status, body) = send(metadata, MultipartConfig::default(), request).await;

    let expected = &http["expected_response"];
    assert_eq!(status.as_u16(), expected["status_code"], "{name}: {body}");
    for (key, value) in expected["body"].as_object().expect("a JSON object") {
        assert_eq!(&body[key], value, "{name}: {key}");
    }
}

#[tokio::test]
async fn should_match_the_fixtures_for_the_limits() {
    const FIXTURES: [&str; 4] = [
        "multipart_too_many_parts",
        "multipart_filename_too_long",
        "text_body_with_boundary_prefix",
        "json_body_with_boundary_prefix",
    ];
    const TESTING_DATA: [&str; 6] = [
        "23_multipart_too_many_parts",
        "24_multipart_filename_too_long",
        "25_multipart_part_too_large",
        "26_multipart_field_too_large",
        "27_text_body_with_boundary_prefix",
        "28_json_body_with_boundary_prefix",
    ];

    let corpus = common::load_fixture("fixtures/multipart.json").expect("the fixtures load");
    for id in FIXTURES {
        let fixture = corpus
            .as_array()
            .and_then(|fixtures| fixtures.iter().find(|fixture| fixture["id"] == id))
            .unwrap_or_else(|| panic!("no fixture {id}"));
        check_fixture(id, &fixture["http"]).await;
    }
    for name in TESTING_DATA {
        let path = format!("testing_data/multipart/{name}.json");
        let fixture = common::load_fixture(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
        check_fixture(name, &fixture).await;
    }
}
