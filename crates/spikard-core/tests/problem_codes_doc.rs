//! The error reference has an entry for every registered problem code.
//!
//! `docs/errors.md` lists the codes between two markers, and every code has a page under `docs/errors/` at the
//! address of its type URI. Both are rendered from [`ProblemCode::iter`]. After a change of the registry, add the
//! code to [`REFERENCE`] and run this test with `SPIKARD_UPDATE_DOCS=1` to write the files.
//!
//! `crates/spikard-graphql/tests/error_pages.rs` does the same for the type URIs that only GraphQL errors have. The
//! first line of a page names the test that owns it.

use spikard_core::{ProblemCode, ProblemDetails, ProblemFieldError};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

const UPDATE_DOCS: &str = "SPIKARD_UPDATE_DOCS";
const BEGIN: &str = "<!-- BEGIN GENERATED PROBLEM CODES -->\n";
const END: &str = "<!-- END GENERATED PROBLEM CODES -->";
/// The first line of a page that `spikard-graphql` renders and checks.
const GRAPHQL_PAGE: &str =
    "<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->\n";

/// What the registry does not say about a code.
struct Reference {
    code: &'static str,
    /// The `detail` member of the example.
    detail: &'static str,
    /// What the reader does about it.
    fix: &'static str,
}

const REFERENCE: &[Reference] = &[
    Reference {
        code: "bad_request",
        detail: "Invalid JSON in request body",
        fix: "Correct the syntax of the request; `detail` says which part could not be read. Do not send the same request again.",
    },
    Reference {
        code: "content_length_mismatch",
        detail: "Content-Length header does not match actual body size",
        fix: "Let the HTTP client set `Content-Length`, or set it to the number of bytes in the body, not the number of characters.",
    },
    Reference {
        code: "multipart_filename_too_long",
        detail: "A file name in the multipart body is too long",
        fix: "Send a shorter `filename` in the `Content-Disposition` header of the part.",
    },
    Reference {
        code: "jsonrpc_invalid_request",
        detail: "The body is not a JSON-RPC 2.0 request",
        fix: "Send an object with `jsonrpc` set to `\"2.0\"`, a `method` string and, for a call that expects an answer, an `id`.",
    },
    Reference {
        code: "unauthorized",
        detail: "The credentials are missing or invalid",
        fix: "Send valid credentials in the header that the route expects. Get a new token when the old one has expired. The response does not say which check failed; the server knows.",
    },
    Reference {
        code: "forbidden",
        detail: "The authenticated caller does not satisfy this route's authorization requirement",
        fix: "Use an identity that has the role, scope or permission of the route. New credentials for the same identity do not help.",
    },
    Reference {
        code: "origin_not_allowed",
        detail: "CORS request from origin 'https://example.org' not allowed",
        fix: "Add the origin to the allowed origins of the route, with its scheme and port. A client that is not a browser can leave out the `Origin` header.",
    },
    Reference {
        code: "not_found",
        detail: "No route matches the request",
        fix: "Check the path of the request and the prefix of the server. When a handler sends this code, the resource does not exist.",
    },
    Reference {
        code: "jsonrpc_method_not_found",
        detail: "No method has the name 'user.get'",
        fix: "Check the `method` member against the methods that the server registers. Names are case-sensitive.",
    },
    Reference {
        code: "method_not_allowed",
        detail: "The path does not accept this method",
        fix: "Use one of the methods in the `Allow` header of the response.",
    },
    Reference {
        code: "request_timeout",
        detail: "The request did not complete within the time limit",
        fix: "Send the body faster, make the handler faster, or raise the time limit of the route. Repeat the request only when it is idempotent: the handler can have done part of its work.",
    },
    Reference {
        code: "conflict",
        detail: "The order was changed by another request",
        fix: "Read the resource again, apply the change to its current state and send a new request.",
    },
    Reference {
        code: "payload_too_large",
        detail: "The request body exceeds the limit of 1048576 bytes",
        fix: "Send a smaller body, or raise the body limit of the route.",
    },
    Reference {
        code: "multipart_too_many_parts",
        detail: "The multipart body has too many parts",
        fix: "Split the upload into several requests.",
    },
    Reference {
        code: "multipart_part_too_large",
        detail: "A file in the multipart body is too large",
        fix: "Send a smaller file, or split it over several requests.",
    },
    Reference {
        code: "multipart_field_too_large",
        detail: "A text field in the multipart body is too large",
        fix: "Shorten the value, or send it as a file part.",
    },
    Reference {
        code: "unsupported_media_type",
        detail: "Unsupported media type",
        fix: "Set `Content-Type` to a type that the route accepts, for example `application/json`, and encode the body that way.",
    },
    Reference {
        code: "unsupported_charset",
        detail: "Unsupported charset 'utf-16' for JSON. Only UTF-8 is supported.",
        fix: "Encode the body as UTF-8 and remove the `charset` parameter or set it to `utf-8`.",
    },
    Reference {
        code: "validation_error",
        detail: "1 validation error in request",
        fix: "Correct every entry of `errors`: `loc` is the path to the rejected value, starting with the part of the request, `type` is the rule that failed, and `ctx` holds the limits of the rule.",
    },
    Reference {
        code: "rate_limited",
        detail: "Too many requests; try again later",
        fix: "Wait for the number of seconds in the `Retry-After` header, then send the request again.",
    },
    Reference {
        code: "headers_too_large",
        detail: "The request headers are too large",
        fix: "Send fewer or shorter headers. Large cookies are the usual cause.",
    },
    Reference {
        code: "internal_server_error",
        detail: "The server failed to process the request",
        fix: "Look in the log of the server: the response never contains the cause. The usual cause is an exception that the handler did not catch.",
    },
    Reference {
        code: "dependency_error",
        detail: "A dependency of the route could not be resolved",
        fix: "Look in the log of the server for the dependency. It is not registered, its factory failed, or the dependencies form a cycle.",
    },
    Reference {
        code: "configuration_error",
        detail: "The server is not configured to process this request",
        fix: "Look in the log of the server for the setting and correct it. The client cannot do anything.",
    },
    Reference {
        code: "response_validation_failed",
        detail: "The response does not match its schema",
        fix: "Look in the log of the server for the location of each failure, then correct the handler or the response schema.",
    },
    Reference {
        code: "service_unavailable",
        detail: "The server is not ready",
        fix: "Send the request again later, and wait longer after each attempt.",
    },
    Reference {
        code: "too_many_connections",
        detail: "The server has reached its connection limit",
        fix: "Close connections that are not used, then connect again later.",
    },
    Reference {
        code: "gateway_timeout",
        detail: "The payment service did not answer in time",
        fix: "Send the request again later. A handler sends this code when a service that it calls is too slow.",
    },
];

fn repository_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(relative)
}

fn reference(code: ProblemCode) -> &'static Reference {
    REFERENCE
        .iter()
        .find(|reference| reference.code == code.as_str())
        .unwrap_or_else(|| panic!("add `{}` to REFERENCE in {}", code.as_str(), file!()))
}

fn table() -> String {
    let mut table = "\n| Code | Status | Meaning |\n| --- | --- | --- |\n".to_string();
    for code in ProblemCode::iter() {
        writeln!(
            table,
            "| [`{}`](errors/{}.md) | {} | {} |",
            code.as_str(),
            code.slug(),
            code.status().as_u16(),
            code.description()
        )
        .expect("a string can be written to");
    }
    table.push('\n');
    table
}

fn example(code: ProblemCode) -> String {
    let problem = ProblemDetails::from_code(code).with_detail(reference(code).detail);
    let problem = if code == ProblemCode::ValidationError {
        problem.with_errors(vec![ProblemFieldError {
            error_type: "missing".to_string(),
            loc: vec!["body".to_string(), "name".to_string()],
            msg: "Field required".to_string(),
            input: None,
            ctx: None,
        }])
    } else {
        problem
    };
    problem.to_json_pretty().expect("a problem serializes")
}

fn page(code: ProblemCode) -> String {
    format!(
        "\
<!-- Generated from ProblemCode by crates/spikard-core/tests/problem_codes_doc.rs. Do not edit. -->

# {title}

{description}

| Member | Value |
| --- | --- |
| `code` | `{code}` |
| `status` | `{status}` |
| `type` | `{type_uri}` |

## Example

```json
{example}
```

## What to do

{fix}

[All problem codes](../errors.md)
",
        title = code.title(),
        description = code.description(),
        code = code.as_str(),
        status = code.status().as_u16(),
        type_uri = code.type_uri(),
        example = example(code),
        fix = reference(code).fix,
    )
}

/// Compare a file with its rendered text, or write it when `SPIKARD_UPDATE_DOCS` is set.
fn check(path: &Path, expected: &str) -> Option<String> {
    let actual = fs::read_to_string(path).unwrap_or_default();
    if actual == expected {
        return None;
    }
    if std::env::var_os(UPDATE_DOCS).is_some() {
        fs::write(path, expected).unwrap_or_else(|error| panic!("cannot write {}: {error}", path.display()));
        return None;
    }
    Some(path.display().to_string())
}

#[test]
fn every_problem_code_has_an_up_to_date_reference_entry() {
    let index_path = repository_path("../../docs/errors.md");
    let index = fs::read_to_string(&index_path).expect("docs/errors.md is readable");
    let (before, rest) = index.split_once(BEGIN).expect("docs/errors.md has the first marker");
    let (_, after) = rest.split_once(END).expect("docs/errors.md has the last marker");

    let mut stale: Vec<String> = check(&index_path, &format!("{before}{BEGIN}{}{END}{after}", table()))
        .into_iter()
        .collect();
    let mut pages = 0;
    for code in ProblemCode::iter() {
        let path = repository_path("../../docs/errors").join(format!("{}.md", code.slug()));
        stale.extend(check(&path, &page(code)));
        pages += 1;
    }

    assert_eq!(pages, ProblemCode::ALL.len());
    assert!(
        stale.is_empty(),
        "run this test with {UPDATE_DOCS}=1 to update:\n{}",
        stale.join("\n")
    );
}

#[test]
fn the_reference_has_no_page_or_text_for_an_unknown_code() {
    let slugs: BTreeSet<String> = ProblemCode::iter().map(|code| format!("{}.md", code.slug())).collect();
    let pages: BTreeSet<String> = fs::read_dir(repository_path("../../docs/errors"))
        .expect("docs/errors is readable")
        .map(|entry| entry.expect("readable entry"))
        .filter(|entry| {
            let text = fs::read_to_string(entry.path()).expect("a page is readable");
            !text.starts_with(GRAPHQL_PAGE)
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(pages, slugs);

    for reference in REFERENCE {
        assert!(
            ProblemCode::from_code(reference.code).is_some(),
            "`{}` is not registered",
            reference.code
        );
    }
    assert_eq!(REFERENCE.len(), ProblemCode::ALL.len());
}

/// The address of a type URI is a page only while the pages are at `<site_url>/errors/<slug>`.
#[test]
fn a_type_uri_is_the_address_of_its_page() {
    let config = fs::read_to_string(repository_path("../../zensical.toml")).expect("zensical.toml is readable");
    let site_url = config
        .lines()
        .find_map(|line| line.strip_prefix("site_url = \"")?.strip_suffix('"'))
        .expect("zensical.toml has a site_url");

    for code in ProblemCode::iter() {
        assert_eq!(
            code.type_uri(),
            format!("{}/errors/{}", site_url.trim_end_matches('/'), code.slug())
        );
    }
}
