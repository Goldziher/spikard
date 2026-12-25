//! Checks over what the fixtures expect: a suite must be able to compare it with a real answer. ~keep

use std::path::PathBuf;

use alef::e2e::fixture::HttpExpectedResponse;
use alef::{FixtureGroup, group_fixtures, load_fixtures};
use serde_json::{Value, json};
use spikard_e2e_http::behaviour::{Behaviour, Catalogue};
use spikard_e2e_http::harness::unknown_path_satisfies;

const ABSENT: &str = "<<absent>>";

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn groups() -> Vec<FixtureGroup> {
    group_fixtures(&load_fixtures(&fixtures_dir()).expect("fixtures load"))
}

#[test]
fn no_expected_value_is_a_pattern() {
    fn strings(value: &Value) -> Vec<&str> {
        match value {
            Value::String(text) => vec![text],
            Value::Array(items) => items.iter().flat_map(strings).collect(),
            Value::Object(fields) => fields.values().flat_map(strings).collect(),
            _ => Vec::new(),
        }
    }
    let groups = groups();
    let mut headers = 0;
    for fixture in groups.iter().flat_map(|group| &group.fixtures) {
        let Some(http) = &fixture.http else { continue };
        let expected = &http.expected_response;
        headers += expected.headers.len();
        let values = expected.headers.values().map(String::as_str);
        // A suite compares the text, so a value like `.*` matches nothing. ~keep
        for value in values.chain(expected.body.iter().flat_map(strings)) {
            assert!(!value.contains(".*"), "{} expects the text `{value}`", fixture.id);
        }
    }
    assert!(headers > 0, "the corpus expects headers");
}

#[test]
fn a_streamed_body_is_the_text_of_its_chunks() {
    let groups = groups();
    let catalogue = Catalogue::load(&fixtures_dir()).expect("every fixture uses the closed vocabulary");
    let mut checked = 0;
    for fixture in groups.iter().flat_map(|group| &group.fixtures) {
        let behaviour = catalogue.get(&fixture.id).and_then(|spec| spec.behaviour.as_ref());
        let Some(Behaviour::Stream { chunks, .. }) = behaviour else {
            continue;
        };
        let body = fixture
            .http
            .as_ref()
            .and_then(|http| http.expected_response.body.as_ref());
        let Some(Value::String(body)) = body else { continue };
        checked += 1;
        assert_eq!(*body, chunks.concat(), "{}", fixture.id);
        // Most suites of alef trim the body before they compare it. ~keep
        assert_eq!(body, body.trim(), "{}", fixture.id);
        // alef writes any other ASCII control character into Zig and Dart source as it is. ~keep
        assert!(
            !body.contains(|c: char| c.is_ascii_control() && c != '\n'),
            "{}",
            fixture.id
        );
    }
    assert!(checked > 0, "the corpus has streamed bodies");
}

#[test]
fn an_unknown_path_satisfies_the_404_of_an_unknown_route_only() {
    let satisfied = |expected: Value| {
        let expected: HttpExpectedResponse = serde_json::from_value(expected).expect("expected response");
        unknown_path_satisfies(&expected)
    };
    assert!(satisfied(json!({ "status_code": 404 })));
    assert!(satisfied(
        json!({ "status_code": 404, "body": "", "headers": { "x-gone": ABSENT } })
    ));
    // The server's own answer, so that a change of its text fails here. ~keep
    let problem = serde_json::to_value(spikard_http::Error::RouteNotFound.to_problem()).expect("a problem is JSON");
    assert!(satisfied(json!({ "status_code": 404, "body": problem })));
    assert!(satisfied(
        json!({ "status_code": 404, "body_partial": { "status": 404 } })
    ));
    assert!(!satisfied(json!({ "status_code": 200 })));
    assert!(!satisfied(json!({ "status_code": 404, "body": { "status": 404 } })));
    assert!(!satisfied(
        json!({ "status_code": 404, "body_partial": { "detail": "Item not found" } })
    ));
    assert!(!satisfied(
        json!({ "status_code": 404, "headers": { "x-here": "<<present>>" } })
    ));
}
