//! The rules of the workload file, and that a spikard server can satisfy it.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use benchmark_harness::Error;
use benchmark_harness::run::verify;
use benchmark_harness::workload::{Category, WorkloadSuite};
use serde_json::{Value, json};

use crate::app;

const WORKLOADS: &str = include_str!("../../../../testing_data/bench/workloads.json");
const WORKLOAD_COUNT: usize = 19;
/// More than the 256 bodies the server's form cache holds.
const REQUESTS: u64 = 300;

fn suite() -> WorkloadSuite {
    WorkloadSuite::bundled().expect("the workload file satisfies its schema")
}

/// Read the workload file after a change to it.
fn parse_changed(change: impl Fn(&mut Value)) -> Result<WorkloadSuite, Error> {
    let mut document = serde_json::from_str(WORKLOADS).expect("JSON");
    change(&mut document);
    WorkloadSuite::parse(&document.to_string())
}

/// The message about a broken rule.
fn problem_after(change: impl Fn(&mut Value)) -> String {
    match parse_changed(change) {
        Err(error @ Error::InvalidDocument { .. }) => error.to_string(),
        other => panic!("expected an invalid document, got {other:?}"),
    }
}

#[test]
fn should_give_every_workload_a_route() {
    assert_eq!(suite().workloads.len(), WORKLOAD_COUNT);
    assert_eq!(suite().cases().count(), WORKLOAD_COUNT);
}

#[tokio::test]
async fn should_accept_a_correct_app_for_every_workload() {
    let suite = suite();
    let address = app::start(&suite, app::no_fault).await;
    let mut failures = Vec::new();
    for case in suite.cases() {
        if let Err(error) = verify(case, address).await {
            failures.push(error.to_string());
        }
    }
    assert_eq!(failures, Vec::<String>::new());
}

/// Headers are left out of what must differ, because a cache would ignore them.
#[test]
fn should_send_a_different_target_or_body_in_every_request() {
    let suite = suite();
    for case in suite.cases() {
        let mut seen = HashSet::new();
        for sequence in 0..REQUESTS {
            let request = case.request(sequence).expect("a valid request");
            let mut hasher = DefaultHasher::new();
            (request.target, request.body).hash(&mut hasher);
            assert!(
                seen.insert(hasher.finish()),
                "workload '{}' repeats itself at request {sequence}",
                case.workload.id
            );
        }
    }
}

#[test]
fn should_send_bodies_of_the_stated_size() {
    let suite = suite();
    for (id, bytes) in [
        ("json-echo-1kb", 1_024),
        ("json-echo-100kb", 102_400),
        ("validated-1kb-valid", 1_024),
        ("validated-1kb-invalid", 1_024),
        ("validated-100kb-valid", 102_400),
        ("validated-100kb-invalid", 102_400),
        ("multipart-1kb", 1_024),
        ("multipart-1mb", 1_048_576),
        ("upload-1mb", 1_048_576),
    ] {
        let request = suite.case(id).expect(id).request(0).expect("a valid request");
        let length = request.body.len();
        assert!((bytes..bytes + 512).contains(&length), "'{id}' sends {length} bytes");
    }
}

#[test]
fn should_reject_a_workload_without_a_response_assertion() {
    let message = problem_after(|document| {
        let response = document["workloads"][0]["response"].as_object_mut().expect("an object");
        response.remove("body");
    });
    assert!(message.contains("/workloads/0"), "{message}");
}

#[test]
fn should_reject_a_static_response_route() {
    let declared = problem_after(|document| document["routes"][0]["static_response"] = json!({ "body": "OK" }));
    assert!(declared.contains("/routes/0"), "{declared}");

    let constant = problem_after(|document| document["routes"][0]["handler"]["respond"] = json!({ "text": "OK" }));
    assert!(
        constant.contains("route 'plain-text' answers every request alike"),
        "{constant}"
    );
}

#[test]
fn should_reject_a_wrong_category() {
    let message = problem_after(|document| {
        for workload in document["workloads"].as_array_mut().expect("an array") {
            if workload["id"] == "path-int" {
                workload["category"] = json!("raw");
            }
        }
    });
    assert!(
        message.contains("workload 'path-int' must be tagged Validated"),
        "{message}"
    );
}

/// Otherwise an app that skips the validation would pass and look fast.
#[test]
fn should_require_a_rejected_request_for_every_validated_route() {
    let suite = suite();
    for route in suite.routes.iter().filter(|route| route.validates_input()) {
        let rejected = suite.cases().filter(|case| case.route.id == route.id).any(|case| {
            assert_eq!(case.workload.category, Category::Validated);
            let checks = case.checks(0).expect("valid checks");
            case.expected(0).expect("a valid response").status == 422
                || checks.iter().any(|(_, _, expected)| expected.status == 422)
        });
        assert!(rejected, "route '{}' has no request that must be rejected", route.id);
    }
}
