//! Go HTTP e2e test generation (server-pattern slice from alef core).
//!
//! This module owns the server-pattern file for spikard's Go e2e suite:
//! - `cmd/harness/main.go` — spawns the SUT as an HTTP server serving fixture responses
//!
//! The shared client-pattern files (go.mod, helpers_test.go, main_test.go, *_test.go
//! test bodies) stay generic in alef. Only the server-spawn harness lives here.
//!
//! Sources (alef `src/e2e/codegen/go.rs`):
//! - `render_harness_main` — renders `cmd/harness/main.go` via Jinja template

use alef::GeneratedFile;
use alef::core::hash::{self, CommentStyle};
use alef::e2e::config::E2eConfig;
use alef::e2e::fixture::FixtureGroup;
use anyhow::Result;
use minijinja::{Environment, context};
use std::path::PathBuf;

use crate::harness::{HarnessRoute, routes_json};

/// Build the private template environment holding the Go HTTP templates.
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
        "go/harness_main.go.jinja".to_owned(),
        include_str!("../../templates/go/harness_main.go.jinja").to_owned(),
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

/// Render the server-pattern `cmd/harness/main.go` that spawns the SUT HTTP server.
///
/// `routes` comes from [`crate::harness::routes`].
#[must_use]
fn render_harness_main(_e2e_config: &E2eConfig, routes: &[HarnessRoute], go_module_path: &str) -> String {
    // JSON never holds a raw newline, so escaping `\` and `"` makes a valid Go string literal. ~keep
    let routes_json = routes_json(routes).replace('\\', "\\\\").replace('"', "\\\"");

    let mut env = Environment::new();
    let harness_template = include_str!("../../templates/go/harness_main.go.jinja");
    env.add_template("harness", harness_template).ok();

    // Sanitize the last path segment into a legal Go import alias: a segment that is a
    // reserved keyword (e.g. `.../packages/go` -> `go`) would fail to compile as
    // `import go "..."`. `go_ident` escapes it (`go` -> `go_`). ~keep
    let import_alias = alef::core::keywords::go_ident(go_module_path.rsplit('/').next().unwrap_or("pkg"));

    let template = env.get_template("harness").unwrap();
    let output = template
        .render(context! {
            imports => vec![go_module_path.to_owned()],
            import_alias => import_alias,
            register_route_method => "RegisterRoute",
            run_method => "Run",
            start_background_method => "StartBackground",
            port => 8012,
            routes_json => routes_json,
        })
        .unwrap_or_default();

    let mut out = hash::header(CommentStyle::DoubleSlash);
    out.push_str(&output);
    out
}

/// Emit the Go server-pattern `GeneratedFile`s.
///
/// Returns `cmd/harness/main.go` under `e2e/go/` when:
/// - at least one fixture has an `http` field, AND
/// - `e2e_config.harness.imports` is non-empty (indicating a binding is wired).
///
/// Returns an empty `Vec` when the gate condition is not met, matching alef's
/// HTTP-only server-harness gate.
pub fn emit(
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &alef::ResolvedCrateConfig,
) -> Result<Vec<GeneratedFile>> {
    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }

    let routes = crate::harness::routes("go", groups, e2e_config)?;
    let call = &e2e_config.call;
    let overrides = call.overrides.get("go");
    let configured_go_module_path = config.go.as_ref().and_then(|go| go.module.as_ref()).cloned();
    let module_path = overrides
        .and_then(|o| o.module.as_ref())
        .cloned()
        .or_else(|| configured_go_module_path.clone())
        .unwrap_or_else(|| call.module.clone());

    let output_base = PathBuf::from(e2e_config.effective_output()).join("go");

    Ok(vec![GeneratedFile {
        path: output_base.join("cmd").join("harness").join("main.go"),
        content: render_harness_main(e2e_config, &routes, &module_path),
        generated_header: true,
    }])
}

#[cfg(test)]
mod tests {
    use super::render_harness_main;
    use alef::e2e::config::E2eConfig;

    #[test]
    fn harness_main_puts_the_binding_import_in_its_own_group() {
        let config: E2eConfig = serde_json::from_value(serde_json::json!({
            "call": { "function": "run", "module": "spikard" }
        }))
        .expect("minimal e2e config");

        let main_go = render_harness_main(&config, &[], "github.com/Goldziher/spikard/packages/go");

        assert!(
            main_go.contains("\t\"syscall\"\n\n\tgo_ \"github.com/Goldziher/spikard/packages/go\"\n)"),
            "binding import must follow the standard library group after one blank line:\n{main_go}"
        );
    }
}
