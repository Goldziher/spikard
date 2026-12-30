//! The registry of problem codes is a contract: a client branches on `code`, so a code never changes its status
//! or its type URI, and the fixtures expect nothing that the registry does not have.

use http::StatusCode;
use serde_json::Value;
use spikard_core::ProblemCode;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

const BASE_URI: &str = "https://goldziher.github.io/spikard/errors/";

/// Every published code. Add a line for a new code; do not change a line.
const PUBLISHED: &[(&str, u16, &str)] = &[
    ("bad_request", 400, "bad-request"),
    ("content_length_mismatch", 400, "content-length-mismatch"),
    ("multipart_filename_too_long", 400, "multipart-filename-too-long"),
    ("jsonrpc_invalid_request", 400, "jsonrpc-invalid-request"),
    ("unauthorized", 401, "unauthorized"),
    ("forbidden", 403, "forbidden"),
    ("origin_not_allowed", 403, "origin-not-allowed"),
    ("not_found", 404, "not-found"),
    ("jsonrpc_method_not_found", 404, "jsonrpc-method-not-found"),
    ("method_not_allowed", 405, "method-not-allowed"),
    ("request_timeout", 408, "request-timeout"),
    ("conflict", 409, "conflict"),
    ("payload_too_large", 413, "payload-too-large"),
    ("multipart_too_many_parts", 413, "multipart-too-many-parts"),
    ("multipart_part_too_large", 413, "multipart-part-too-large"),
    ("multipart_field_too_large", 413, "multipart-field-too-large"),
    ("unsupported_media_type", 415, "unsupported-media-type"),
    ("unsupported_charset", 415, "unsupported-charset"),
    ("validation_error", 422, "validation-error"),
    ("rate_limited", 429, "rate-limited"),
    ("headers_too_large", 431, "headers-too-large"),
    ("internal_server_error", 500, "internal-server-error"),
    ("dependency_error", 500, "dependency-error"),
    ("configuration_error", 500, "configuration-error"),
    ("response_validation_failed", 500, "response-validation-failed"),
    ("service_unavailable", 503, "service-unavailable"),
    ("too_many_connections", 503, "too-many-connections"),
    ("gateway_timeout", 504, "gateway-timeout"),
];

/// Fixtures whose error body does not come from the error type of the server, and why.
const OTHER_BODIES: &[(&str, &str)] = &[
    (
        "prevalidation_rate_limit_exceeded_short_circuit",
        "a hook writes the body",
    ),
    (
        "prehandler_authentication_failed_short_circuit",
        "a hook writes the body",
    ),
    (
        "prehandler_authorization_forbidden_short_circuit",
        "a hook writes the body",
    ),
    ("onerror_error_logging", "a hook writes the body"),
    ("jsonrpc_config_batch_disabled", "JSON-RPC has its own error object"),
];

/// Fixtures of framework errors that expect only the status: their purpose is to fail when a server replays the
/// expected response.
const WITHOUT_BODY: &[&str] = &[
    "negative_control_response",
    "negative_control_response_validation",
    "negative_control_server_config",
];

fn repository_dir(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(name)
}

fn json_files(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
        let path = entry.expect("readable directory entry").path();
        if path.is_dir() {
            json_files(&path, found);
        } else if path.extension().is_some_and(|extension| extension == "json") {
            found.push(path);
        }
    }
}

/// Call `visit` with every problem document of the registry inside `value`.
fn visit_problems<'a>(value: &'a Value, visit: &mut impl FnMut(&'a Value, &'a str)) {
    match value {
        Value::Object(members) => {
            if let Some(type_uri) = members.get("type").and_then(Value::as_str)
                && type_uri.starts_with(BASE_URI)
            {
                visit(value, type_uri);
            }
            for (name, member) in members {
                match member {
                    // ~keep The `extensions` of a GraphQL error are not a problem document. Their type is checked by
                    // `crates/spikard-graphql/tests/error_pages.rs`.
                    Value::Object(extensions) if name == "extensions" => {
                        for extension in extensions.values() {
                            visit_problems(extension, visit);
                        }
                    }
                    _ => visit_problems(member, visit),
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                visit_problems(item, visit);
            }
        }
        _ => {}
    }
}

/// Every fixture with an `http` block, with its file name.
fn http_fixtures() -> Vec<(String, Value)> {
    let mut files = Vec::new();
    json_files(&repository_dir("fixtures"), &mut files);
    let mut fixtures = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).expect("a fixture file is readable");
        // ~keep `schema.json` is an object, not a list of fixtures.
        let Ok(Value::Array(items)) = serde_json::from_str(&text) else {
            continue;
        };
        let name = file
            .file_name()
            .map_or_default(|name| name.to_string_lossy().into_owned());
        fixtures.extend(
            items
                .into_iter()
                .filter(|item| item["http"].is_object())
                .map(|item| (name.clone(), item)),
        );
    }
    fixtures
}

fn is_framework_error(fixture: &Value) -> bool {
    let expected = &fixture["http"]["expected_response"]["status_code"];
    let is_error = expected.as_u64().is_some_and(|status| status >= 400);
    is_error && fixture["behaviour"]["status"] != *expected
}

#[test]
fn a_published_code_keeps_its_status_and_type_uri() {
    let registered: Vec<_> = ProblemCode::iter()
        .map(|code| (code.as_str(), code.status().as_u16(), code.type_uri()))
        .collect();
    let published: Vec<_> = PUBLISHED
        .iter()
        .map(|(code, status, slug)| (*code, *status, format!("{BASE_URI}{slug}")))
        .collect();

    assert_eq!(registered, published);
}

/// The status mapping of ADR 0029.
#[test]
fn the_registry_follows_the_status_mapping() {
    let mapping = [
        (ProblemCode::BadRequest, StatusCode::BAD_REQUEST),
        (ProblemCode::Unauthorized, StatusCode::UNAUTHORIZED),
        (ProblemCode::Forbidden, StatusCode::FORBIDDEN),
        (ProblemCode::NotFound, StatusCode::NOT_FOUND),
        (ProblemCode::RequestTimeout, StatusCode::REQUEST_TIMEOUT),
        (ProblemCode::PayloadTooLarge, StatusCode::PAYLOAD_TOO_LARGE),
        (ProblemCode::ValidationError, StatusCode::UNPROCESSABLE_ENTITY),
        (ProblemCode::RateLimited, StatusCode::TOO_MANY_REQUESTS),
        (ProblemCode::InternalServerError, StatusCode::INTERNAL_SERVER_ERROR),
        (ProblemCode::GatewayTimeout, StatusCode::GATEWAY_TIMEOUT),
    ];
    for (code, status) in mapping {
        assert_eq!(code.status(), status, "{code:?}");
    }
}

#[test]
fn every_problem_in_the_fixtures_matches_the_registry() {
    for tree in ["fixtures", "testing_data"] {
        let mut files = Vec::new();
        json_files(&repository_dir(tree), &mut files);

        let mut examined = 0;
        let mut wrong = Vec::new();
        for file in &files {
            let text = fs::read_to_string(file).expect("a fixture file is readable");
            // ~keep testing_data holds a few documents that are invalid on purpose.
            let Ok(document) = serde_json::from_str::<Value>(&text) else {
                continue;
            };
            visit_problems(&document, &mut |problem, type_uri| {
                examined += 1;
                let code = ProblemCode::from_type_uri(type_uri);
                let matches = code.is_some_and(|code| {
                    problem["code"] == code.as_str() && problem["status"] == code.status().as_u16()
                });
                if !matches {
                    wrong.push(format!("{}: {problem}", file.display()));
                }
            });
        }

        assert!(examined > 0, "{tree} has no problem document");
        assert!(wrong.is_empty(), "{tree}:\n{}", wrong.join("\n"));
    }
}

#[test]
fn every_error_body_that_the_framework_makes_is_a_registered_problem() {
    let mut examined = 0;
    let mut wrong = Vec::new();
    let mut excused = BTreeSet::new();
    let mut without_body = BTreeSet::new();
    let fixtures = http_fixtures();
    for (file, fixture) in fixtures.iter().filter(|(_, fixture)| is_framework_error(fixture)) {
        let id = fixture["id"].as_str().unwrap_or_default();
        let response = &fixture["http"]["expected_response"];
        let body = &response["body"];
        if body.is_null() {
            without_body.insert(id);
            continue;
        }
        examined += 1;
        if let Some(code) = body["code"].as_str().and_then(ProblemCode::from_code) {
            if response["status_code"] != code.status().as_u16() {
                wrong.push(format!("{file} {id}: {} with the body {body}", response["status_code"]));
            }
            continue;
        }
        if OTHER_BODIES.iter().any(|(other, _)| *other == id) {
            excused.insert(id.to_string());
        } else {
            wrong.push(format!("{file} {id}: {body}"));
        }
    }

    assert!(examined > OTHER_BODIES.len(), "only {examined} error bodies found");
    assert!(
        wrong.is_empty(),
        "not a registered problem with the status of its code:\n{}",
        wrong.join("\n")
    );
    let status_only: BTreeSet<&str> = WITHOUT_BODY.iter().copied().collect();
    assert_eq!(
        without_body, status_only,
        "give the fixture a body, or list it in WITHOUT_BODY"
    );
    let listed: BTreeSet<String> = OTHER_BODIES.iter().map(|(id, _)| (*id).to_string()).collect();
    assert_eq!(
        excused, listed,
        "remove the fixtures that are problems now from OTHER_BODIES"
    );
}

#[test]
fn a_malformed_body_and_a_schema_failure_each_have_a_fixture() {
    let fixtures = http_fixtures();
    let expected = |id: &str| {
        let (_, fixture) = fixtures
            .iter()
            .find(|(_, fixture)| fixture["id"] == id)
            .unwrap_or_else(|| panic!("no fixture has the id {id}"));
        let response = &fixture["http"]["expected_response"];
        (response["status_code"].clone(), response["body"]["code"].clone())
    };

    assert_eq!(
        expected("malformed_json_body"),
        (Value::from(400), Value::from("bad_request"))
    );
    assert_eq!(
        expected("body_field_type_error_string_for_float"),
        (Value::from(422), Value::from("validation_error"))
    );
}
