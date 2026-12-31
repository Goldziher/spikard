//! Kotlin HTTP e2e test generation.
//!
//! This module owns the server-pattern files of spikard's Kotlin e2e suite:
//! - `HarnessMain.kt` — serves the fixture routes through the Kotlin package
//! - `harness_routes.json` — the routes the harness registers, as a classpath resource
//!
//! The tests are alef's: they send their requests to `SUT_URL`. alef has no harness support for Kotlin, so the
//! hand-written `build.gradle.kts` of the suite starts `HarnessMain` and sets that variable. ~keep

use alef::GeneratedFile;
use alef::ResolvedCrateConfig;
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use minijinja::{Environment, context};
use std::path::PathBuf;

use crate::harness::routes_json;

/// Render `HarnessMain.kt` for server-pattern e2e tests.
fn render_harness_main(e2e_config: &E2eConfig, package: &str) -> Result<String> {
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    env.add_template(
        "kotlin/harness_main.jinja",
        include_str!("../../templates/kotlin/harness_main.jinja"),
    )?;
    let ctx = context! {
        package => package,
        host => e2e_config.harness.host.as_str(),
        port => e2e_config.harness.port,
    };
    Ok(env.get_template("kotlin/harness_main.jinja")?.render(ctx)?)
}

/// Emit Kotlin's server-pattern files, gated like the Java ones: HTTP fixtures present and a harness
/// import configured.
///
/// Files produced:
/// - `e2e/kotlin/src/test/kotlin/{package}/e2e/HarnessMain.kt`
/// - `e2e/kotlin/src/test/resources/harness_routes.json`
///
/// # Errors
///
/// Fails when the fixtures cannot be planned or the template cannot be rendered.
pub fn emit(
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
) -> Result<Vec<GeneratedFile>> {
    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }

    let routes = crate::harness::routes("kotlin", groups, e2e_config)?;
    let package = config.kotlin_package();

    let test_root = PathBuf::from(e2e_config.effective_output())
        .join("kotlin")
        .join("src")
        .join("test");
    let mut harness_dir = test_root.join("kotlin");
    for segment in package.split('.') {
        harness_dir = harness_dir.join(segment);
    }

    Ok(vec![
        GeneratedFile {
            path: harness_dir.join("e2e").join("HarnessMain.kt"),
            content: render_harness_main(e2e_config, &package)?,
            generated_header: true,
        },
        GeneratedFile {
            path: test_root.join("resources").join("harness_routes.json"),
            content: format!("{}\n", routes_json(&routes)),
            generated_header: false,
        },
    ])
}
