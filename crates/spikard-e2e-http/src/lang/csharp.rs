//! C# e2e suite against the binding's own server.
//!
//! Files, below `e2e/csharp/server/`:
//! - `FixtureServer.cs` registers the routes on `App`, starts it for the test run and stops it.
//! - `FixtureRequest.cs` sends the request of a fixture and checks the response.
//! - `FixtureTests.cs` has one test per fixture, grouped in one class per category.
//! - `harness_routes.json` holds the routes, and `requests.json` the requests with what to expect.
//!
//! alef writes `TestSetup.cs`, which starts its mock server, and would write `tests/`, a suite against it.
//! `skip_languages` of `[crates.e2e.call]` in `alef.toml` stops the suite. Two generators must not write one
//! path, so this module cannot replace `TestSetup.cs`. The hand-owned project file leaves it out of the build.

use std::path::PathBuf;

use alef::GeneratedFile;
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use heck::ToUpperCamelCase;
use minijinja::{Environment, context};

use crate::harness::routes_json;
use crate::request::{requests_json, sent};

const LANGUAGE: &str = "csharp";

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
    let classes: Vec<_> = groups
        .iter()
        .map(|group| {
            (
                group,
                sent(LANGUAGE, group)
                    .map(|(fixture, _)| fixture.id.clone())
                    .collect::<Vec<_>>(),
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
            content: format!("{}\n", requests_json(LANGUAGE, groups)),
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
    fn a_header_value_is_compared_as_a_whole() {
        let code = file("FixtureRequest.cs");
        let (_, check) = code.split_once("static void CheckHeader(").unwrap();
        let (check, _) = check.split_once("static async Task CheckBodyAsync(").unwrap();
        assert!(check.contains("Comparable(name, expected) == Comparable(name, actual)"));
        for partial in ["Assert.Contains(", "Assert.StartsWith(", "actual.Contains("] {
            assert!(!check.contains(partial), "CheckHeader uses `{partial}`");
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
