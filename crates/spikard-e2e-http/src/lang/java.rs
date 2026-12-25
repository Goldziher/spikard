//! Java HTTP e2e test generation (server-pattern slice from alef core).
//!
//! This module owns the server-pattern files for spikard's Java e2e suite:
//! - `HarnessMain.java` — spawns the SUT as an HTTP server via the binding
//! - `harness_routes.json` — the routes the harness registers, as a classpath resource
//! - `*Test.java` — per-category JUnit 5 test files with server-pattern `@BeforeAll`/`@AfterAll` harness spawn
//!
//! The shared client-pattern files (pom.xml, project scaffold, mock-server listener, test method bodies)
//! stay generic in alef. Only the server-pattern slice (harness spawn and per-test fixture loading) lives here.
//!
//! For now, this module emits HarnessMain.java and harness_routes.json only. Test file generation
//! with full @BeforeAll/@AfterAll harness spawn blocks remains in alef; after full port completion
//! and alef updates to skip Java test emission, this module will handle full test file generation.

use alef::GeneratedFile;
use alef::ResolvedCrateConfig;
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use minijinja::{Environment, context};
use std::path::PathBuf;

use crate::harness::routes_json;

/// Build the private template environment holding the Java HTTP templates.
fn make_env() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .expect("valid whitespace syntax config"),
    );
    env.add_template_owned(
        "java/harness_main.jinja".to_owned(),
        include_str!("../../templates/java/harness_main.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env
}

/// Render a named template from the local environment.
fn render(env: &Environment<'static>, name: &str, ctx: minijinja::Value) -> String {
    env.get_template(name)
        .expect("template must exist")
        .render(ctx)
        .unwrap_or_default()
}

/// Render HarnessMain.java for server-pattern e2e tests.
///
/// This harness loads its routes from a classpath resource, registers them via
/// the app binding, and serves on a port read from SUT_URL env var or the
/// configured default. Tests hit the real SUT at /fixtures/<fixture_id>{path}.
#[must_use]
fn render_harness_main(e2e_config: &E2eConfig, java_group_id: &str, binding_pkg: &str) -> String {
    let host = &e2e_config.harness.host;
    let port = e2e_config.harness.port;
    let app_class_owned = e2e_config.harness.app_class_for_lang("java");
    let app_class = app_class_owned.as_deref().unwrap_or("App");
    let run_method_owned = e2e_config.harness.run_method_for_lang("java");
    let run_method = run_method_owned.as_deref().unwrap_or("run");
    let register_method = e2e_config
        .harness
        .register_method_idiomatic("java")
        .unwrap_or_else(|| "registerAppRoute".to_string());
    let register_method = if register_method == "route" {
        "registerAppRoute".to_string()
    } else {
        register_method
    };
    let body_field = &e2e_config.harness.response_body_field;

    let default_harness_port = E2eConfig::default().harness.port;

    let ctx = context! {
        java_group_id => java_group_id,
        binding_pkg => binding_pkg,
        app_class => app_class,
        run_method => run_method,
        register_method => register_method.as_str(),
        response_body_field => body_field.as_str(),
        host => host,
        port => port,
        default_port => default_harness_port,
    };

    render(&make_env(), "java/harness_main.jinja", ctx)
}

/// Emit Java's server-pattern files.
///
/// Returns the server-pattern `GeneratedFile`s at `e2e/java/...`, gated identically
/// to alef's prior emission: HTTP fixtures present and a harness import configured.
///
/// Files produced:
/// - `e2e/java/src/test/java/{package}/e2e/HarnessMain.java`
/// - `e2e/java/src/test/resources/harness_routes.json`
///
/// For this initial port, Java test file generation is left to alef. After alef is
/// updated to skip Java test emission when spikard-e2e-http is present, this module
/// will be extended to emit full test files with harness spawn blocks.
pub fn emit(
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
) -> Result<Vec<GeneratedFile>> {
    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }

    let routes = crate::harness::routes("java", groups, e2e_config)?;
    let java_group_id = config.java_group_id();
    let binding_pkg = config.java_package();

    let output_base = PathBuf::from(e2e_config.effective_output()).join("java");
    let mut test_base = output_base.join("src").join("test").join("java");
    for segment in java_group_id.split('.') {
        test_base = test_base.join(segment);
    }
    let test_base = test_base.join("e2e");

    let files: Vec<GeneratedFile> = vec![
        GeneratedFile {
            path: test_base.join("HarnessMain.java"),
            content: render_harness_main(e2e_config, &java_group_id, &binding_pkg),
            generated_header: true,
        },
        GeneratedFile {
            path: output_base
                .join("src")
                .join("test")
                .join("resources")
                .join("harness_routes.json"),
            content: format!("{}\n", routes_json(&routes)),
            generated_header: false,
        },
    ];

    Ok(files)
}
