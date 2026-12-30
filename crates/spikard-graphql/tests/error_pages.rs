//! Every type URI of a [`GraphQLError`] has a page in the error reference.
//!
//! An error about the GraphQL document has a type URI that is not in the registry of problem codes. This test renders
//! its page under `docs/errors/` and the table between two markers of `docs/errors.md`. The other errors use the type
//! of a [`ProblemCode`], whose page `crates/spikard-core/tests/problem_codes_doc.rs` renders. After a change, run this
//! test with `SPIKARD_UPDATE_DOCS=1` to write the files.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;
use spikard_graphql::GraphQLError;
use spikard_http::ProblemCode;

/// `PROBLEM_BASE_URI` of `spikard-core`, which is not a dependency of `spikard-graphql`.
const BASE_URI: &str = "https://goldziher.github.io/spikard/errors/";
const UPDATE_DOCS: &str = "SPIKARD_UPDATE_DOCS";
const BEGIN: &str = "<!-- BEGIN GENERATED GRAPHQL ERRORS -->\n";
const END: &str = "<!-- END GENERATED GRAPHQL ERRORS -->";
/// The first line of every page of this test. The test of the problem codes skips the pages that have it.
const HEADER: &str =
    "<!-- Generated from GraphQLError by crates/spikard-graphql/tests/error_pages.rs. Do not edit. -->\n";

/// One value of every variant, with the message of the example. [`reference`] does not compile without the variant.
fn every_error() -> Vec<GraphQLError> {
    vec![
        GraphQLError::ParseError("expected a selection set at line 3".to_string()),
        GraphQLError::JsonError("the value of `filter` is not valid JSON".to_string()),
        GraphQLError::ValidationError("Query string cannot be empty".to_string()),
        GraphQLError::ExecutionError("the order service did not answer".to_string()),
        GraphQLError::ComplexityLimitExceeded,
        GraphQLError::DepthLimitExceeded,
        GraphQLError::IntrospectionDisabled,
        GraphQLError::SchemaBuildError(String::new()),
        GraphQLError::RequestHandlingError(String::new()),
        GraphQLError::SerializationError(String::new()),
        GraphQLError::AuthenticationError(String::new()),
        GraphQLError::AuthorizationError(String::new()),
        GraphQLError::NotFound(String::new()),
        GraphQLError::RateLimitExceeded {
            message: String::new(),
            retry_after: None,
        },
        GraphQLError::InvalidInput { message: String::new() },
        GraphQLError::InternalError(String::new()),
    ]
}

/// What the page says and the error does not.
struct Reference {
    title: &'static str,
    description: &'static str,
    /// What the reader does about it.
    fix: &'static str,
}

/// The text of the page, or `None` for an error that has the type of a [`ProblemCode`].
///
/// A new variant needs an arm here and a value in [`every_error`].
const fn reference(error: &GraphQLError) -> Option<Reference> {
    let (title, description, fix) = match error {
        GraphQLError::ParseError(_) => (
            "GraphQL Parse Error",
            "The text of the GraphQL document is not valid GraphQL syntax.",
            "Correct the syntax of the document. Only application code that returns `GraphQLError::ParseError` sends this type: for a document that does not parse, Spikard sends the message and the location without `extensions`.",
        ),
        GraphQLError::JsonError(_) => (
            "GraphQL JSON Error",
            "A JSON value inside a GraphQL operation cannot be read.",
            "Correct the JSON value. Only application code that returns `GraphQLError::JsonError` sends this type: Spikard answers a request body that is not valid JSON with the problem code `bad_request`.",
        ),
        GraphQLError::ValidationError(_) => (
            "GraphQL Validation Failed",
            "The GraphQL document is not valid, for example because it is empty.",
            "Send a document with at least one operation. When the document does not match the schema, for example because a field is unknown, Spikard sends the message and the location without `extensions`.",
        ),
        GraphQLError::ExecutionError(_) => (
            "GraphQL Execution Error",
            "The GraphQL operation failed while it was executed.",
            "Read `message`. Only application code that returns `GraphQLError::ExecutionError` sends this type: for an error of a resolver, Spikard sends the message and the path of the field without this type.",
        ),
        GraphQLError::ComplexityLimitExceeded => (
            "GraphQL Complexity Limit Exceeded",
            "The GraphQL operation selects more than the complexity limit of the schema allows. No resolver ran.",
            "Select fewer fields, or split the operation. The server sets the limit with `SchemaConfig::set_complexity_limit`. For a schema built from SDL, the setting is `DynamicSchemaConfig::max_complexity`, and `extensions` has only the `code`.",
        ),
        GraphQLError::DepthLimitExceeded => (
            "GraphQL Depth Limit Exceeded",
            "The selections of the GraphQL operation are nested deeper than the depth limit of the schema allows. No resolver ran.",
            "Nest fewer selections. The server sets the limit with `SchemaConfig::set_depth_limit`. For a schema built from SDL, the setting is `DynamicSchemaConfig::max_depth`, and `extensions` has only the `code`.",
        ),
        GraphQLError::IntrospectionDisabled => (
            "GraphQL Introspection Disabled",
            "The GraphQL operation selects `__schema` or `__type`, and the schema has introspection turned off.",
            "Get the schema from its owner, or turn introspection on in the server with `SchemaConfig::set_introspection_enabled`. It is off by default. For a schema built from SDL, the setting is `DynamicSchemaConfig::introspection_enabled`, and the error is an unknown field without `extensions`.",
        ),
        GraphQLError::SchemaBuildError(_)
        | GraphQLError::RequestHandlingError(_)
        | GraphQLError::SerializationError(_)
        | GraphQLError::AuthenticationError(_)
        | GraphQLError::AuthorizationError(_)
        | GraphQLError::NotFound(_)
        | GraphQLError::RateLimitExceeded { .. }
        | GraphQLError::InvalidInput { .. }
        | GraphQLError::InternalError(_) => return None,
    };
    Some(Reference {
        title,
        description,
        fix,
    })
}

fn repository_path(relative: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").join(relative)
}

/// The `type` that a response with this error carries.
fn type_uri(error: &GraphQLError) -> String {
    let response = error.to_graphql_response();
    let type_uri = response["errors"][0]["extensions"]["type"]
        .as_str()
        .expect("an error has a type");
    if let Err(failure) = error.clone().into_handler_result() {
        assert_eq!(
            failure.to_problem().type_uri,
            type_uri,
            "{error:?} has a different type over HTTP"
        );
    }
    type_uri.to_string()
}

fn slug(error: &GraphQLError) -> String {
    type_uri(error)
        .strip_prefix(BASE_URI)
        .unwrap_or_else(|| panic!("the type of {error:?} is outside {BASE_URI}"))
        .to_string()
}

/// The errors with a page of this test, with the text of the page.
fn documented() -> Vec<(GraphQLError, Reference)> {
    every_error()
        .into_iter()
        .filter_map(|error| reference(&error).map(|reference| (error, reference)))
        .collect()
}

fn table() -> String {
    let mut table = "\n| Code | Meaning |\n| --- | --- |\n".to_string();
    for (error, reference) in documented() {
        writeln!(
            table,
            "| [`{}`](errors/{}.md) | {} |",
            error.error_code(),
            slug(&error),
            reference.description
        )
        .expect("a string can be written to");
    }
    table.push('\n');
    table
}

fn page(error: &GraphQLError, reference: &Reference) -> String {
    format!(
        "\
{HEADER}
# {title}

{description}

!!! warning \"Rust-only preview\"
    GraphQL is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it.

| Member of `extensions` | Value |
| --- | --- |
| `code` | `{code}` |
| `status` | `{status}` |
| `type` | `{type_uri}` |

## Example

```json
{example}
```

The error is an entry of `errors` in a GraphQL response, so the HTTP status is `{status}`.

## What to do

{fix}

[All problem codes](../errors.md)
",
        title = reference.title,
        description = reference.description,
        code = error.error_code(),
        status = error.status_code(),
        type_uri = type_uri(error),
        example = serde_json::to_string_pretty(&error.to_graphql_response()).expect("a response serializes"),
        fix = reference.fix,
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
fn every_graphql_type_has_an_up_to_date_page() {
    let index_path = repository_path("docs/errors.md");
    let index = fs::read_to_string(&index_path).expect("docs/errors.md is readable");
    let (before, rest) = index.split_once(BEGIN).expect("docs/errors.md has the first marker");
    let (_, after) = rest.split_once(END).expect("docs/errors.md has the last marker");

    let mut stale: Vec<String> = check(&index_path, &format!("{before}{BEGIN}{}{END}{after}", table()))
        .into_iter()
        .collect();
    let documented = documented();
    for (error, reference) in &documented {
        assert_eq!(ProblemCode::from_type_uri(&type_uri(error)), None, "{error:?}");
        let path = repository_path("docs/errors").join(format!("{}.md", slug(error)));
        stale.extend(check(&path, &page(error, reference)));
    }

    assert!(!documented.is_empty());
    assert!(
        stale.is_empty(),
        "run this test with {UPDATE_DOCS}=1 to update:\n{}",
        stale.join("\n")
    );
}

#[test]
fn an_error_without_a_page_of_its_own_has_the_type_of_a_problem_code() {
    let shared: Vec<_> = every_error()
        .into_iter()
        .filter(|error| reference(error).is_none())
        .collect();

    assert!(!shared.is_empty());
    for error in shared {
        assert!(
            ProblemCode::from_type_uri(&type_uri(&error)).is_some(),
            "{error:?} has the type {}, which has no page",
            type_uri(&error)
        );
    }
}

#[test]
fn no_page_is_left_for_a_type_that_no_error_has() {
    let expected: BTreeSet<String> = documented()
        .iter()
        .map(|(error, _)| format!("{}.md", slug(error)))
        .collect();
    let pages: BTreeSet<String> = fs::read_dir(repository_path("docs/errors"))
        .expect("docs/errors is readable")
        .map(|entry| entry.expect("readable entry"))
        .filter(|entry| {
            fs::read_to_string(entry.path())
                .expect("a page is readable")
                .starts_with(HEADER)
        })
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();

    assert_eq!(pages, expected);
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

/// Call `visit` with every `extensions` object inside `value` that has a type of the error reference.
///
/// `crates/spikard-core/tests/problem_codes.rs` checks every other object with such a type.
fn visit_extensions<'a>(value: &'a Value, visit: &mut impl FnMut(&'a Value)) {
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                if name == "extensions" && member["type"].as_str().is_some_and(|uri| uri.starts_with(BASE_URI)) {
                    visit(member);
                }
                visit_extensions(member, visit);
            }
        }
        Value::Array(items) => {
            for item in items {
                visit_extensions(item, visit);
            }
        }
        _ => {}
    }
}

#[test]
fn the_types_in_the_fixtures_are_types_of_graphql_errors() {
    let known: BTreeMap<&'static str, Value> = every_error()
        .iter()
        .map(|error| {
            let mut response = error.to_graphql_response();
            (error.error_code(), response["errors"][0]["extensions"].take())
        })
        .collect();

    let mut files = Vec::new();
    for tree in ["fixtures", "testing_data"] {
        json_files(&repository_path(tree), &mut files);
    }

    let mut examined = 0;
    for file in &files {
        let text = fs::read_to_string(file).expect("a fixture file is readable");
        // ~keep testing_data can hold documents that are invalid on purpose.
        let Ok(document) = serde_json::from_str::<Value>(&text) else {
            continue;
        };
        visit_extensions(&document, &mut |extensions| {
            examined += 1;
            let code = extensions["code"].as_str().unwrap_or_default();
            assert_eq!(known.get(code), Some(extensions), "{}", file.display());
        });
    }

    assert!(examined > 0, "no fixture has the type of a GraphQL error");
}
