//! Compares a response with the expected one.

use serde_json::Value;

use crate::client::ReceivedResponse;
use crate::workload::{ExpectedBody, ExpectedHeader, ExpectedResponse};
use crate::{Error, schema};

const EXCERPT_CHARS: usize = 200;

/// List how a response differs from the expected one; empty if it does not.
///
/// # Errors
/// If the expected body is a schema that is itself invalid.
pub fn differences(expected: &ExpectedResponse, actual: &ReceivedResponse) -> Result<Vec<String>, Error> {
    let mut differences = Vec::new();
    if actual.status != expected.status {
        differences.push(format!("status is {}, expected {}", actual.status, expected.status));
    }
    for (name, header) in &expected.headers {
        differences.extend(header_difference(name, header, actual));
    }
    match &expected.body {
        None => {}
        Some(ExpectedBody::Text(text)) => {
            if actual.body != text.as_bytes() {
                differences.push(format!("body is {:?}, expected {text:?}", excerpt(&actual.body)));
            }
        }
        Some(ExpectedBody::Json(value)) => match serde_json::from_slice(&actual.body) {
            Ok(body) => differences.extend(json_difference("", value, &body)),
            Err(error) => differences.push(not_json(actual, &error)),
        },
        Some(ExpectedBody::Schema(document)) => match serde_json::from_slice(&actual.body) {
            Ok(body) => differences.extend(schema::problems("the expected body", document, &body)?),
            Err(error) => differences.push(not_json(actual, &error)),
        },
    }
    Ok(differences)
}

fn header_difference(name: &str, expected: &ExpectedHeader, actual: &ReceivedResponse) -> Option<String> {
    let Some(value) = actual.headers.get(name) else {
        return Some(format!("header '{name}' is missing"));
    };
    let value = String::from_utf8_lossy(value.as_bytes());
    match expected {
        ExpectedHeader::Equals(text) if value != *text => {
            Some(format!("header '{name}' is {value:?}, expected {text:?}"))
        }
        ExpectedHeader::StartsWith(text) if !value.starts_with(text) => Some(format!(
            "header '{name}' is {value:?}, expected it to start with {text:?}"
        )),
        _ => None,
    }
}

/// The first difference, so that a wrong 100 KB body does not fill the terminal.
fn json_difference(path: &str, expected: &Value, actual: &Value) -> Option<String> {
    match (expected, actual) {
        (Value::Object(expected), Value::Object(actual)) => expected
            .iter()
            .find_map(|(name, value)| {
                let path = format!("{path}/{name}");
                actual.get(name).map_or_else(
                    || Some(format!("body has no '{path}'")),
                    |found| json_difference(&path, value, found),
                )
            })
            .or_else(|| {
                let extra = actual.keys().find(|name| !expected.contains_key(*name))?;
                Some(format!("body has an unexpected '{path}/{extra}'"))
            }),
        (Value::Array(expected), Value::Array(actual)) if expected.len() == actual.len() => expected
            .iter()
            .zip(actual)
            .enumerate()
            .find_map(|(index, (expected, actual))| json_difference(&format!("{path}/{index}"), expected, actual)),
        _ if expected == actual => None,
        _ => Some(format!(
            "body at '{path}' is {}, expected {}",
            excerpt(actual.to_string().as_bytes()),
            excerpt(expected.to_string().as_bytes())
        )),
    }
}

fn not_json(actual: &ReceivedResponse, error: &serde_json::Error) -> String {
    format!("body {:?} is not JSON: {error}", excerpt(&actual.body))
}

fn excerpt(body: &[u8]) -> String {
    String::from_utf8_lossy(body).chars().take(EXCERPT_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use bytes::Bytes;
    use http::{HeaderMap, HeaderValue};
    use serde_json::json;
    use std::collections::BTreeMap;
    use std::time::Duration;

    fn received(status: u16, body: &Value) -> ReceivedResponse {
        ReceivedResponse {
            status,
            headers: HeaderMap::from_iter([(
                http::header::CONTENT_TYPE,
                HeaderValue::from_static("application/json; charset=utf-8"),
            )]),
            body: Bytes::from(body.to_string()),
            elapsed: Duration::ZERO,
        }
    }

    fn expected(headers: &[(&str, ExpectedHeader)], body: ExpectedBody) -> ExpectedResponse {
        ExpectedResponse {
            status: 200,
            headers: headers
                .iter()
                .map(|(name, header)| ((*name).to_string(), header.clone()))
                .collect::<BTreeMap<_, _>>(),
            body: Some(body),
        }
    }

    #[test]
    fn should_accept_the_expected_response() {
        let expected = expected(
            &[(
                "content-type",
                ExpectedHeader::StartsWith("application/json".to_string()),
            )],
            ExpectedBody::Json(json!({ "a": 1, "b": [true, null] })),
        );
        let actual = received(200, &json!({ "b": [true, null], "a": 1 }));
        assert_eq!(differences(&expected, &actual).expect("valid"), Vec::<String>::new());
    }

    #[test]
    fn should_report_status_header_and_body() {
        let expected = expected(
            &[
                ("content-type", ExpectedHeader::Equals("application/json".to_string())),
                ("x-request-id", ExpectedHeader::Equals("1".to_string())),
            ],
            ExpectedBody::Json(json!({ "items": [{ "id": 1 }, { "id": 2 }] })),
        );
        let actual = received(500, &json!({ "items": [{ "id": 1 }, { "id": 3 }] }));
        assert_eq!(
            differences(&expected, &actual).expect("valid"),
            [
                "status is 500, expected 200",
                "header 'content-type' is \"application/json; charset=utf-8\", expected \"application/json\"",
                "header 'x-request-id' is missing",
                "body at '/items/1/id' is 3, expected 2",
            ]
        );
    }

    #[test]
    fn should_report_missing_and_unexpected_fields() {
        let expected = expected(&[], ExpectedBody::Json(json!({ "a": 1 })));
        for (body, message) in [
            (json!({}), "body has no '/a'"),
            (json!({ "a": 1, "b": 2 }), "body has an unexpected '/b'"),
        ] {
            assert_eq!(differences(&expected, &received(200, &body)).expect("valid"), [message]);
        }
    }

    #[test]
    fn should_report_a_body_that_breaks_the_schema() {
        let expected = expected(&[], ExpectedBody::Schema(json!({ "required": ["errors"] })));
        let found = differences(&expected, &received(200, &json!({ "title": "x" }))).expect("valid");
        assert_eq!(found.len(), 1);
        let none = differences(&expected, &received(200, &json!({ "errors": [] }))).expect("valid");
        assert_eq!(none, Vec::<String>::new());
    }
}
