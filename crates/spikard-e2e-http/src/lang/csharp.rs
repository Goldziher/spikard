//! C# e2e suite against the binding's own server.
//!
//! Files, below `e2e/csharp/server/`:
//! - `FixtureServer.cs` registers the routes on `App`, starts it for the test run and stops it.
//! - `FixtureRequest.cs` sends the request of a fixture and checks the response.
//! - `FixtureTests.cs` has one test per fixture, grouped in one class per category.
//! - `harness_routes.json` holds the routes, and `requests.json` the requests with what to expect.
//!
//! alef also writes `TestSetup.cs` and `tests/`, a suite against its mock server. Two generators must
//! not write one path, so this module cannot replace those files. The hand-owned project file leaves
//! them out of the build instead.

use std::path::PathBuf;

use alef::GeneratedFile;
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::{Fixture, FixtureGroup, HttpFixture};
use anyhow::Result;
use heck::ToUpperCamelCase;
use minijinja::{Environment, context};
use serde_json::{Map, Value, json};

use crate::driver::has_meaningful_body;
use crate::harness::routes_json;

const LANGUAGE: &str = "csharp";
const DEFAULT_CONTENT_TYPE: &str = "application/json";

const TEMPLATES: [(&str, &str); 3] = [
    (
        "FixtureServer.cs",
        include_str!("../../templates/csharp/FixtureServer.cs.jinja"),
    ),
    (
        "FixtureRequest.cs",
        include_str!("../../templates/csharp/FixtureRequest.cs.jinja"),
    ),
    (
        "FixtureTests.cs",
        include_str!("../../templates/csharp/FixtureTests.cs.jinja"),
    ),
];

/// Emit the C# suite. Emits nothing without HTTP fixtures or without a configured harness.
///
/// # Errors
///
/// Returns an error if the routes cannot be planned, see [`crate::harness::routes`], or a template does
/// not render.
pub fn emit(groups: &[FixtureGroup], e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>> {
    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }
    let routes = crate::harness::routes(LANGUAGE, groups, e2e_config)?;
    let requests: Map<String, Value> = groups
        .iter()
        .flat_map(sent)
        .map(|(fixture, http)| (fixture.id.clone(), request(fixture, http)))
        .collect();
    let classes: Vec<_> = groups
        .iter()
        .map(|group| {
            (
                group,
                sent(group).map(|(fixture, _)| fixture.id.as_str()).collect::<Vec<_>>(),
            )
        })
        .filter(|(_, ids)| !ids.is_empty())
        .map(|(group, ids)| {
            context! {
                category => &group.category,
                class_name => format!("{}Tests", group.category.to_upper_camel_case()),
                ids => ids,
            }
        })
        .collect();

    let base = PathBuf::from(e2e_config.effective_output())
        .join(LANGUAGE)
        .join("server");
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    let values = context! { groups => classes };
    let mut files = vec![
        GeneratedFile {
            path: base.join("harness_routes.json"),
            content: format!("{}\n", routes_json(&routes)),
            generated_header: false,
        },
        GeneratedFile {
            path: base.join("requests.json"),
            content: format!("{}\n", Value::Object(requests)),
            generated_header: false,
        },
    ];
    for (name, template) in TEMPLATES {
        files.push(GeneratedFile {
            path: base.join(name),
            content: env.render_str(template, &values)?,
            generated_header: true,
        });
    }
    Ok(files)
}

/// The fixtures of a group that the suite sends. One without a route is sent too, so that it fails.
fn sent(group: &FixtureGroup) -> impl Iterator<Item = (&Fixture, &HttpFixture)> {
    group.fixtures.iter().filter_map(|fixture| {
        let skipped = fixture.skip.as_ref().is_some_and(|skip| skip.should_skip(LANGUAGE));
        Some((fixture, fixture.http.as_ref()?)).filter(|_| !skipped)
    })
}

/// What `FixtureRequest.cs` sends for a fixture and what it expects.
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use alef::E2eConfig;
    use alef::{group_fixtures, load_fixtures};

    use super::emit;

    const PROJECT: &str = include_str!("../../../../e2e/csharp/Spikard.E2eTests.csproj");
    const REGISTRY_PROJECT: &str = include_str!("../../../../test_apps/csharp/Spikard.E2eTests.csproj");

    fn file(name: &str) -> String {
        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures");
        let groups = group_fixtures(&load_fixtures(&fixtures).unwrap());
        let mut config = E2eConfig {
            fixtures: fixtures.display().to_string(),
            ..E2eConfig::default()
        };
        config.harness.imports = vec!["spikard".to_owned()];
        let path = Path::new("csharp/server").join(name);
        let files = emit(&groups, &config).unwrap();
        files
            .into_iter()
            .find(|file| file.path.ends_with(&path))
            .unwrap()
            .content
    }

    #[test]
    fn a_request_without_a_server_address_fails() {
        let code = file("FixtureRequest.cs");
        assert!(code.contains(r#"throw new InvalidOperationException("SUT_URL is not set"#));
        for fallback in ["MOCK_SERVER_URL", "localhost", "127.0.0.1"] {
            assert!(!code.contains(fallback), "{fallback}");
        }
    }

    #[test]
    fn the_harness_uses_the_binding_for_its_whole_life() {
        let code = file("FixtureServer.cs");
        for call in [
            "App _app = new()",
            "_app.Route(",
            "_app.StartAsync()",
            "_app.StopAsync()",
        ] {
            assert!(code.contains(call), "{call}");
        }
        assert!(
            !code.contains("Process"),
            "the harness runs in the test process and stops itself"
        );
    }

    #[test]
    fn every_fixture_with_a_request_has_a_test() {
        let requests: serde_json::Value = serde_json::from_str(&file("requests.json")).unwrap();
        let requests = requests.as_object().unwrap();
        assert!(requests.len() > 500, "{}", requests.len());
        let tests = file("FixtureTests.cs");
        for id in requests.keys() {
            assert!(tests.contains(&format!("[InlineData(\"{id}\")]")), "{id}");
        }
        assert_eq!(tests.matches("[InlineData(").count(), requests.len());

        let limited = &requests["rate_limit_exceeded_returns_429"];
        assert_eq!(limited["warmup"], 1);
        assert_eq!(limited["status"], 429);
    }

    #[test]
    fn the_projects_leave_out_the_replay_suite() {
        for project in [PROJECT, REGISTRY_PROJECT] {
            assert!(project.contains(r#"<Compile Remove="TestSetup.cs;tests/**/*.cs" />"#));
            assert!(project.contains(r#"<None Update="server/*.json" CopyToOutputDirectory="PreserveNewest" />"#));
        }
    }
}
