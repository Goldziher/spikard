//! The problem that a status alone stands for, for host languages that build a problem document.
//!
//! The table is a copy, written by hand, of the general problem of each status that Spikard answers
//! with. Nothing compares it with the core, so change both together. A binding uses `about:blank` for
//! any other status.

use minijinja::{Value, context};

/// The media type of a problem document, in the spelling of the core.
pub const PROBLEM_CONTENT_TYPE: &str = "application/problem+json; charset=utf-8";

const TYPE_URI_BASE: &str = "https://goldziher.github.io/spikard/errors/";

const PROBLEMS: [(u16, &str, &str); 15] = [
    (400, "bad_request", "Bad Request"),
    (401, "unauthorized", "Unauthorized"),
    (403, "forbidden", "Forbidden"),
    (404, "not_found", "Resource Not Found"),
    (405, "method_not_allowed", "Method Not Allowed"),
    (408, "request_timeout", "Request Timeout"),
    (409, "conflict", "Conflict"),
    (413, "payload_too_large", "Payload Too Large"),
    (415, "unsupported_media_type", "Unsupported Media Type"),
    (422, "validation_error", "Request Validation Failed"),
    (429, "rate_limited", "Rate Limit Exceeded"),
    (431, "headers_too_large", "Request Headers Too Large"),
    (500, "internal_server_error", "Internal Server Error"),
    (503, "service_unavailable", "Service Unavailable"),
    (504, "gateway_timeout", "Gateway Timeout"),
];

/// The table as template values with the keys `status`, `code`, `type_uri` and `title`.
#[must_use]
pub fn template_values() -> Vec<Value> {
    PROBLEMS
        .iter()
        .map(|&(status, code, title)| {
            context! {
                status,
                code,
                title,
                type_uri => format!("{TYPE_URI_BASE}{}", code.replace('_', "-")),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{PROBLEMS, template_values};

    #[test]
    fn statuses_are_distinct_errors_in_ascending_order() {
        assert!(PROBLEMS.windows(2).all(|pair| pair[0].0 < pair[1].0));
        assert!(PROBLEMS.iter().all(|(status, ..)| (400..600).contains(status)));
    }

    #[test]
    fn the_type_uri_ends_with_the_code_in_kebab_case() {
        let not_found = &template_values()[3];
        let uri = not_found.get_attr("type_uri").unwrap().to_string();
        assert_eq!(uri, "https://goldziher.github.io/spikard/errors/not-found");
    }
}
