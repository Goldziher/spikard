//! A status that a middleware answers with needs that middleware in the fixture. ~keep

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::Value;

fn corpus() -> Vec<Value> {
    let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
    std::fs::read_dir(directory)
        .expect("fixtures directory")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
        .filter(|path| !path.ends_with("schema.json"))
        .flat_map(|path| {
            let text = std::fs::read_to_string(&path).expect("fixture file");
            serde_json::from_str::<Vec<Value>>(&text).expect("a list of fixtures")
        })
        .collect()
}

/// The middleware that makes the framework answer with `status`, for a status no other setting explains.
const fn middleware_behind(status: u64) -> &'static [&'static str] {
    match status {
        401 => &["jwt_auth", "api_key_auth", "lifecycle_hooks"],
        403 => &["authorization", "cors", "lifecycle_hooks"],
        408 => &["request_timeout"],
        413 => &["body_limit"],
        429 => &["rate_limit", "lifecycle_hooks"],
        _ => &[],
    }
}

#[test]
fn a_status_from_a_middleware_needs_its_configuration() {
    let mut seen = BTreeSet::new();
    let mut unexplained = Vec::new();
    for fixture in corpus() {
        let status_at = |pointer: &str| fixture.pointer(pointer).and_then(Value::as_u64);
        let Some(expected) = status_at("/http/expected_response/status_code") else {
            continue;
        };
        let causes = middleware_behind(expected);
        // ~keep The limits of a multipart body have defaults, so they apply without a middleware.
        let multipart_limit = fixture
            .pointer("/http/expected_response/body/code")
            .and_then(Value::as_str)
            .is_some_and(|code| code.starts_with("multipart_"));
        if causes.is_empty() || multipart_limit || status_at("/behaviour/status") == Some(expected) {
            continue;
        }
        seen.insert(expected);
        let configured = |name: &&str| {
            fixture
                .pointer(&format!("/http/handler/middleware/{name}"))
                .is_some_and(|config| !config.is_null())
        };
        if !causes.iter().any(configured) {
            unexplained.push(format!(
                "{} expects {expected} without any of {causes:?}",
                fixture["id"]
            ));
        }
    }
    assert_eq!(seen, BTreeSet::from([401, 403, 408, 413, 429]));
    assert!(unexplained.is_empty(), "{unexplained:#?}");
}

#[test]
fn an_auth_rejection_expects_a_problem_document() {
    let mut checked = BTreeSet::new();
    let mut wrong = Vec::new();
    for fixture in corpus() {
        let Some(expected) = fixture
            .pointer("/http/expected_response/status_code")
            .and_then(Value::as_u64)
        else {
            continue;
        };
        let configured = |name: &str| {
            fixture
                .pointer(&format!("/http/handler/middleware/{name}"))
                .is_some_and(|config| !config.is_null())
        };
        let rejected_by_auth = match expected {
            401 => configured("jwt_auth") || configured("api_key_auth"),
            403 => configured("authorization"),
            _ => false,
        };
        let Some(body) = fixture
            .pointer("/http/expected_response/body")
            .filter(|body| rejected_by_auth && !body.is_null())
        else {
            continue;
        };
        checked.insert(expected);
        let is_problem = ["type", "title", "detail"]
            .iter()
            .all(|member| body.get(member).is_some_and(Value::is_string))
            && body.get("status").and_then(Value::as_u64) == Some(expected);
        if !is_problem {
            wrong.push(format!("{} expects {body}", fixture["id"]));
        }
    }
    assert_eq!(checked, BTreeSet::from([401, 403]));
    assert!(wrong.is_empty(), "{wrong:#?}");
}
