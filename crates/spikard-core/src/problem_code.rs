//! The registry of problem codes.
//!
//! Every problem document that Spikard builds carries one of these codes. A code fixes the HTTP
//! status, the title and the type URI, so a client can branch on the code alone.

use http::StatusCode;

/// Base of every type URI in the registry. The slug of the code follows it.
pub const PROBLEM_BASE_URI: &str = "https://goldziher.github.io/spikard/errors/";

// ~keep One table generates the variants and `ALL`, so a code cannot be missing from the iterator that
// the reference page and the registry tests read.
macro_rules! problem_codes {
    ($(
        $variant:ident {
            code: $code:literal,
            status: $status:ident,
            slug: $slug:literal,
            title: $title:literal,
            description: $description:literal $(,)?
        }
    ),+ $(,)?) => {
        /// A stable machine identifier for one kind of problem.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum ProblemCode {
            $(#[doc = $description] $variant,)+
        }

        impl ProblemCode {
            /// Every registered code, in order of status.
            pub const ALL: &'static [Self] = &[$(Self::$variant),+];

            /// Iterate over every registered code.
            pub fn iter() -> impl Iterator<Item = Self> {
                Self::ALL.iter().copied()
            }

            /// The value of the `code` member, for example `validation_error`.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $code,)+ }
            }

            /// Find a code by the value of its `code` member.
            #[must_use]
            pub fn from_code(code: &str) -> Option<Self> {
                Self::iter().find(|known| known.as_str() == code)
            }

            /// Find a code by its type URI.
            #[must_use]
            pub fn from_type_uri(type_uri: &str) -> Option<Self> {
                let slug = type_uri.strip_prefix(PROBLEM_BASE_URI)?;
                Self::iter().find(|known| known.slug() == slug)
            }

            /// The HTTP status of the response.
            #[must_use]
            pub const fn status(self) -> StatusCode {
                match self { $(Self::$variant => StatusCode::$status,)+ }
            }

            /// The `title` member, which is the same for every occurrence.
            #[must_use]
            pub const fn title(self) -> &'static str {
                match self { $(Self::$variant => $title,)+ }
            }

            /// The last segment of the type URI, for example `validation-error`.
            #[must_use]
            pub const fn slug(self) -> &'static str {
                match self { $(Self::$variant => $slug,)+ }
            }

            /// The `type` member.
            #[must_use]
            pub fn type_uri(self) -> String {
                format!("{PROBLEM_BASE_URI}{}", self.slug())
            }

            /// One sentence that says when the code is used, for the reference page.
            #[must_use]
            pub const fn description(self) -> &'static str {
                match self { $(Self::$variant => $description,)+ }
            }
        }
    };
}

problem_codes! {
    BadRequest {
        code: "bad_request",
        status: BAD_REQUEST,
        slug: "bad-request",
        title: "Bad Request",
        description: "The request is malformed, for example its body is not valid JSON.",
    },
    ContentLengthMismatch {
        code: "content_length_mismatch",
        status: BAD_REQUEST,
        slug: "content-length-mismatch",
        title: "Content-Length header mismatch",
        description: "The `Content-Length` header does not match the size of the body.",
    },
    MultipartFilenameTooLong {
        code: "multipart_filename_too_long",
        status: BAD_REQUEST,
        slug: "multipart-filename-too-long",
        title: "Multipart Filename Too Long",
        description: "A file name in a multipart body is longer than the limit.",
    },
    JsonrpcInvalidRequest {
        code: "jsonrpc_invalid_request",
        status: BAD_REQUEST,
        slug: "jsonrpc-invalid-request",
        title: "Invalid JSON-RPC Request",
        description: "The body is not a valid JSON-RPC 2.0 request.",
    },
    Unauthorized {
        code: "unauthorized",
        status: UNAUTHORIZED,
        slug: "unauthorized",
        title: "Unauthorized",
        description: "The credentials are missing or invalid.",
    },
    Forbidden {
        code: "forbidden",
        status: FORBIDDEN,
        slug: "forbidden",
        title: "Forbidden",
        description: "The caller is authenticated but not permitted to do this.",
    },
    OriginNotAllowed {
        code: "origin_not_allowed",
        status: FORBIDDEN,
        slug: "origin-not-allowed",
        title: "Origin Not Allowed",
        description: "The `Origin` header is not in the list of allowed origins.",
    },
    NotFound {
        code: "not_found",
        status: NOT_FOUND,
        slug: "not-found",
        title: "Resource Not Found",
        description: "No route or resource matches the request.",
    },
    JsonrpcMethodNotFound {
        code: "jsonrpc_method_not_found",
        status: NOT_FOUND,
        slug: "jsonrpc-method-not-found",
        title: "JSON-RPC Method Not Found",
        description: "No JSON-RPC method has the requested name.",
    },
    MethodNotAllowed {
        code: "method_not_allowed",
        status: METHOD_NOT_ALLOWED,
        slug: "method-not-allowed",
        title: "Method Not Allowed",
        description: "The path exists but does not accept this HTTP method.",
    },
    RequestTimeout {
        code: "request_timeout",
        status: REQUEST_TIMEOUT,
        slug: "request-timeout",
        title: "Request Timeout",
        description: "The request was not received or answered within the time limit.",
    },
    Conflict {
        code: "conflict",
        status: CONFLICT,
        slug: "conflict",
        title: "Conflict",
        description: "The request conflicts with the current state of the resource.",
    },
    PayloadTooLarge {
        code: "payload_too_large",
        status: PAYLOAD_TOO_LARGE,
        slug: "payload-too-large",
        title: "Payload Too Large",
        description: "The body is larger than the limit.",
    },
    MultipartTooManyParts {
        code: "multipart_too_many_parts",
        status: PAYLOAD_TOO_LARGE,
        slug: "multipart-too-many-parts",
        title: "Too Many Multipart Parts",
        description: "A multipart body has more parts than the limit.",
    },
    MultipartPartTooLarge {
        code: "multipart_part_too_large",
        status: PAYLOAD_TOO_LARGE,
        slug: "multipart-part-too-large",
        title: "Multipart Part Too Large",
        description: "A file in a multipart body is larger than the limit.",
    },
    MultipartFieldTooLarge {
        code: "multipart_field_too_large",
        status: PAYLOAD_TOO_LARGE,
        slug: "multipart-field-too-large",
        title: "Multipart Field Too Large",
        description: "A text field in a multipart body is larger than the limit.",
    },
    UnsupportedMediaType {
        code: "unsupported_media_type",
        status: UNSUPPORTED_MEDIA_TYPE,
        slug: "unsupported-media-type",
        title: "Unsupported Media Type",
        description: "The route does not accept the content type of the body.",
    },
    UnsupportedCharset {
        code: "unsupported_charset",
        status: UNSUPPORTED_MEDIA_TYPE,
        slug: "unsupported-charset",
        title: "Unsupported Charset",
        description: "The character set of the body is not supported.",
    },
    ValidationError {
        code: "validation_error",
        status: UNPROCESSABLE_ENTITY,
        slug: "validation-error",
        title: "Request Validation Failed",
        description: "The request is well formed but does not match its schema; `errors` lists each failure.",
    },
    RateLimited {
        code: "rate_limited",
        status: TOO_MANY_REQUESTS,
        slug: "rate-limited",
        title: "Rate Limit Exceeded",
        description: "Too many requests; the `Retry-After` header says when to try again.",
    },
    HeadersTooLarge {
        code: "headers_too_large",
        status: REQUEST_HEADER_FIELDS_TOO_LARGE,
        slug: "headers-too-large",
        title: "Request Headers Too Large",
        description: "The request headers are larger than the limit.",
    },
    InternalServerError {
        code: "internal_server_error",
        status: INTERNAL_SERVER_ERROR,
        slug: "internal-server-error",
        title: "Internal Server Error",
        description: "The server failed to process the request.",
    },
    DependencyError {
        code: "dependency_error",
        status: INTERNAL_SERVER_ERROR,
        slug: "dependency-error",
        title: "Dependency Resolution Failed",
        description: "A dependency of the route could not be resolved.",
    },
    ConfigurationError {
        code: "configuration_error",
        status: INTERNAL_SERVER_ERROR,
        slug: "configuration-error",
        title: "Configuration Error",
        description: "The server configuration does not allow the request to be processed.",
    },
    ResponseValidationFailed {
        code: "response_validation_failed",
        status: INTERNAL_SERVER_ERROR,
        slug: "response-validation-failed",
        title: "Response Validation Failed",
        description: "The response of the handler does not match its schema.",
    },
    ServiceUnavailable {
        code: "service_unavailable",
        status: SERVICE_UNAVAILABLE,
        slug: "service-unavailable",
        title: "Service Unavailable",
        description: "The server is not ready to process requests.",
    },
    TooManyConnections {
        code: "too_many_connections",
        status: SERVICE_UNAVAILABLE,
        slug: "too-many-connections",
        title: "Too Many Connections",
        description: "The server has reached its limit of open connections.",
    },
    GatewayTimeout {
        code: "gateway_timeout",
        status: GATEWAY_TIMEOUT,
        slug: "gateway-timeout",
        title: "Gateway Timeout",
        description: "An upstream service did not answer in time; Spikard itself never sends this code.",
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const REGISTERED_CODES: usize = 28;

    #[test]
    fn every_code_has_an_error_status_and_a_type_uri() {
        let mut examined = 0;
        for code in ProblemCode::iter() {
            let status = code.status();
            assert!(
                status.is_client_error() || status.is_server_error(),
                "{code:?} has status {status}"
            );
            assert_eq!(code.type_uri(), format!("{PROBLEM_BASE_URI}{}", code.slug()));
            assert!(!code.title().is_empty(), "{code:?} has no title");
            assert!(code.description().ends_with('.'), "{code:?} has no description");
            examined += 1;
        }
        assert_eq!(examined, REGISTERED_CODES);
    }

    #[test]
    fn codes_and_slugs_are_unique_and_differ_only_in_the_separator() {
        let codes: HashSet<_> = ProblemCode::iter().map(ProblemCode::as_str).collect();
        let slugs: HashSet<_> = ProblemCode::iter().map(ProblemCode::slug).collect();
        assert_eq!(codes.len(), REGISTERED_CODES);
        assert_eq!(slugs.len(), REGISTERED_CODES);

        for code in ProblemCode::iter() {
            assert_eq!(code.as_str().replace('_', "-"), code.slug());
        }
    }

    #[test]
    fn a_code_is_found_by_its_string_and_by_its_type_uri() {
        for code in ProblemCode::iter() {
            assert_eq!(ProblemCode::from_code(code.as_str()), Some(code));
            assert_eq!(ProblemCode::from_type_uri(&code.type_uri()), Some(code));
        }
        assert_eq!(ProblemCode::from_code("about_blank"), None);
        assert_eq!(ProblemCode::from_type_uri("about:blank"), None);
        assert_eq!(ProblemCode::from_type_uri("https://example.com/errors/not-found"), None);
    }

    #[test]
    fn malformed_syntax_and_schema_failures_have_different_statuses() {
        assert_eq!(ProblemCode::BadRequest.status(), StatusCode::BAD_REQUEST);
        assert_eq!(ProblemCode::ValidationError.status(), StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(ProblemCode::RequestTimeout.status(), StatusCode::REQUEST_TIMEOUT);
        assert_eq!(ProblemCode::DependencyError.status(), StatusCode::INTERNAL_SERVER_ERROR);
    }
}
