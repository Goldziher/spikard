//! Dart HTTP e2e test generation (server-pattern slice from alef core).
//!
//! This module owns the server-pattern file for spikard's Dart e2e suite:
//! - `app_harness.dart` — spawns the SUT as an HTTP server via the FFI binding
//!
//! The shared client-pattern files (`pubspec.yaml`, `dart_test.yaml`, test files)
//! stay generic in alef. Only the server-spawn app harness lives here.
//!
//! Sources (alef `src/e2e/codegen/dart/project.rs`):
//! - `render_app_harness` (3-arg: groups, e2e_config, pkg_name)

use alef::GeneratedFile;
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use minijinja::{Environment, context};
use std::path::PathBuf;

use crate::harness::{HarnessRoute, routes_json};

/// Build the private template environment holding the Dart HTTP templates.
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
        "dart/app_harness.dart.jinja".to_owned(),
        include_str!("../../templates/dart/app_harness.dart.jinja").to_owned(),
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

/// Render the server-pattern `app_harness.dart` that spawns the SUT HTTP server.
///
/// `routes` comes from [`crate::harness::routes`].
#[must_use]
fn render_app_harness(routes: &[HarnessRoute], e2e_config: &E2eConfig, pkg_name: &str) -> String {
    let bridge_module = format!("{pkg_name}_bridge_generated");

    let ctx = context! {
        routes_json => routes_json(routes),
        pkg_name => pkg_name,
        bridge_module => bridge_module,
        host => &e2e_config.harness.host,
        port => e2e_config.harness.port,
    };
    render(&make_env(), "dart/app_harness.dart.jinja", ctx)
}

/// Emit the Dart server-pattern `GeneratedFile`s.
///
/// Returns `app_harness.dart` under `e2e/dart/` when:
/// - at least one fixture has an `http` field, AND
/// - `e2e_config.harness.imports` is non-empty (indicating a binding is wired).
///
/// Returns an empty `Vec` when the gate condition is not met, matching alef's
/// `has_http_fixtures` guard at `dart.rs:75-84`.
pub fn emit(
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &alef::ResolvedCrateConfig,
) -> Result<Vec<GeneratedFile>> {
    let has_http_fixtures = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http_fixtures || e2e_config.harness.imports.is_empty() {
        return Ok(Vec::new());
    }

    let routes = crate::harness::routes("dart", groups, e2e_config)?;
    let dart_pkg = e2e_config.resolve_package("dart");
    let pkg_name = dart_pkg
        .as_ref()
        .and_then(|p| p.name.as_ref())
        .cloned()
        .unwrap_or_else(|| config.dart_pubspec_name());

    let output_base = PathBuf::from(e2e_config.effective_output()).join("dart");

    Ok(vec![GeneratedFile {
        path: output_base.join("app_harness.dart"),
        content: render_app_harness(&routes, e2e_config, &pkg_name),
        generated_header: true,
    }])
}
