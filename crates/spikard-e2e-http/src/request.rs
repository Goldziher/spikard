//! What a data-driven suite sends for a fixture, and what it expects back.
//!
//! A suite that does not spell out each request in its own language embeds this JSON next to its tests.

use alef::e2e::fixture::{Fixture, FixtureGroup, HttpFixture};
use serde_json::{Map, Value, json};

use crate::driver::has_meaningful_body;

const DEFAULT_CONTENT_TYPE: &str = "application/json";

/// The fixtures of a group that the suite of `language` sends, with their HTTP part.
///
/// A fixture that has no route because of a recorded gap is sent too, so that its test fails.
pub fn sent<'a>(language: &str, group: &'a FixtureGroup) -> impl Iterator<Item = (&'a Fixture, &'a HttpFixture)> {
    group.fixtures.iter().filter_map(move |fixture| {
        let skipped = fixture.skip.as_ref().is_some_and(|skip| skip.should_skip(language));
        let http = fixture.http.as_ref()?;
        (!skipped).then_some((fixture, http))
    })
}

/// Every request the suite of `language` sends, as one JSON object keyed by fixture identifier.
#[must_use]
pub fn requests_json(language: &str, groups: &[FixtureGroup]) -> String {
    let requests: Map<String, Value> = groups
        .iter()
        .flat_map(|group| sent(language, group))
        .map(|(fixture, http)| (fixture.id.clone(), request(fixture, http)))
        .collect();
    Value::Object(requests).to_string()
}

fn request(fixture: &Fixture, http: &HttpFixture) -> Value {
    let request = &http.request;
    let expected = &http.expected_response;
    let body = request.body.as_ref().map(|body| match body {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    });
    let mut headers = request.headers.clone();
    if let Some(content_type) = &request.content_type {
        headers.retain(|name, _| !name.eq_ignore_ascii_case("content-type"));
        headers.insert("content-type".to_owned(), content_type.clone());
    } else if body.is_some() && !headers.keys().any(|name| name.eq_ignore_ascii_case("content-type")) {
        headers.insert("content-type".to_owned(), DEFAULT_CONTENT_TYPE.to_owned());
    }
    if !request.cookies.is_empty() {
        let cookies: Vec<_> = request
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        headers.insert("cookie".to_owned(), cookies.join("; "));
    }
    let warmup = http
        .handler
        .middleware
        .as_ref()
        .and_then(|middleware| middleware.rate_limit.as_ref()?.get("warmup_requests")?.as_u64())
        .unwrap_or_default();
    let messages: Vec<_> = expected
        .validation_errors
        .iter()
        .flatten()
        .map(|error| error.msg.as_str())
        .collect();
    json!({
        "method": request.method.to_uppercase(),
        "path": format!("/fixtures/{}{}", fixture.id, request.path),
        "headers": headers,
        "body": body,
        "warmup": warmup,
        "status": expected.status_code,
        "response_headers": expected.headers,
        "response_body": expected.body.as_ref().filter(|_| has_meaningful_body(expected)),
        "partial_body": expected.body_partial,
        "validation_messages": messages,
    })
}
