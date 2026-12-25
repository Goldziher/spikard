//! Node HTTP e2e generation: the server-pattern `app_harness.mjs` and the `globalSetup.ts` that spawns it.
//!
//! alef renders the test files themselves and the rest of the project.

use alef::core::hash::{self, CommentStyle};
use alef::e2e::config::E2eConfig;
use minijinja::{Environment, context};

use crate::harness::{HarnessRoute, routes_json};

/// Build the private template environment holding the TypeScript HTTP templates.
///
/// Mirrors the `make_env` pattern in `spikard-alef-ext::emit::magnus`: each
/// template is embedded via `include_str!` so the crate is self-contained and
/// does not depend on alef's shared `crate::e2e::template_env` registry.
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
        "typescript/app_harness.mjs.jinja".to_owned(),
        include_str!("../../templates/typescript/app_harness.mjs.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "typescript/globalSetup_server.ts.jinja".to_owned(),
        include_str!("../../templates/typescript/globalSetup_server.ts.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env
}

/// Render the server-pattern `globalSetup.ts` that spawns the `app_harness.mjs`
/// subprocess and exposes it to the vitest suite. Ported verbatim from alef's
/// `typescript/config.rs::render_global_setup(true)`.
#[must_use]
pub fn render_global_setup_server() -> String {
    let header = hash::header(CommentStyle::DoubleSlash);
    let env = make_env();
    render(
        &env,
        "typescript/globalSetup_server.ts.jinja",
        context! { header => header },
    )
}

/// Render a named template from the local environment.
fn render(env: &Environment<'static>, name: &str, ctx: minijinja::Value) -> String {
    env.get_template(name)
        .expect("template must exist")
        .render(ctx)
        .unwrap_or_default()
}

/// Render the `app_harness.mjs` that spawns the SUT HTTP server.
///
/// `routes` comes from [`crate::harness::routes`].
#[must_use]
pub fn render_app_harness(e2e_config: &E2eConfig, routes: &[HarnessRoute]) -> String {
    let host = &e2e_config.harness.host;
    let port = e2e_config.harness.port;
    let header = hash::header(CommentStyle::DoubleSlash);

    let import_name = e2e_config
        .harness
        .imports_for_lang("node")
        .into_iter()
        .next()
        .unwrap_or_else(|| "app".to_owned());
    let app_class = e2e_config.harness.app_class_for_lang("node");
    let method_enum = &e2e_config.harness.method_enum;
    let run_method = e2e_config.harness.run_method_for_lang("node");
    let route_builder_class = e2e_config.harness.route_builder.as_deref().unwrap_or("RouteBuilder");
    let server_config_factory = e2e_config.harness.server_config_factory_for_lang("node");
    let server_config_factory_import = e2e_config
        .harness
        .server_config_factory_import_for_lang("node")
        .unwrap_or_else(|| "ServerConfig".to_string());

    let env = make_env();
    render(
        &env,
        "typescript/app_harness.mjs.jinja",
        context! {
            header => header,
            host => host,
            port => port,
            response_body_field => e2e_config.harness.response_body_field.as_str(),
            routes_json => routes_json(routes),
            import_name => import_name,
            app_class => app_class.as_deref().unwrap_or("App"),
            method_enum => method_enum.as_deref().unwrap_or("Method"),
            route_builder_class => route_builder_class,
            run_method => run_method.as_deref().unwrap_or("run"),
            server_config_factory => server_config_factory,
            server_config_factory_import => server_config_factory_import,
        },
    )
}
