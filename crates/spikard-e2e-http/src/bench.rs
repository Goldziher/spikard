//! The benchmark apps: one app for the Rust core and one for each Tier 1 binding.
//!
//! All four serve the routes of `testing_data/bench/workloads.json`. Unlike the e2e harnesses they do not
//! interpret the routes when they run, because that would be measured as well: each route becomes a handler
//! as a user would write it, on the same public API and with the same `[crates.e2e.harness]` settings.
//!
//! `tools/benchmark-harness` reads the emitted `apps.json`, checks the responses of every app and compares
//! the bindings with the Rust app.

use std::path::PathBuf;

use alef::core::config::e2e::DependencyMode;
use alef::core::hash::{self, CommentStyle};
use alef::{E2eConfig, GeneratedFile};
use minijinja::{AutoEscape, Environment, UndefinedBehavior, context};
use serde_json::{Value, json};

mod code;
pub mod workload;

use code::{JavaScript, Python, Ruby, Rust, Syntax};
use workload::{BenchError, Piece, Reference, Response, Route, Template};

/// The e2e language whose run emits the apps. All four are emitted together, because their results are only
/// comparable if they were generated from the same workload file.
pub const EMITTED_WITH: &str = "rust";

/// The Python version the app is pinned to. It is part of the path of the installed package.
pub const PYTHON_VERSION: &str = "3.15";

/// Directory of the apps inside the e2e output.
const DIRECTORY: &str = "bench";
/// The file `tools/benchmark-harness` finds the apps in.
const APP_LIST: &str = "apps.json";
/// Name of the crate and binary of the Rust app.
const RUST_APP: &str = "spikard-bench-app";
/// Server processes of each app. The harness compares only apps with the same number.
const WORKERS: u32 = 1;
const WORKLOADS: &str = include_str!("../../../testing_data/bench/workloads.json");

/// Emit the four apps and the list of them.
///
/// Nothing is emitted for the registry apps, which test published packages, or without a harness.
///
/// # Errors
/// If the workload file asks for something no handler can do, or `[crates.e2e.harness]` lacks a setting.
pub fn emit(e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>, BenchError> {
    if e2e_config.dep_mode == DependencyMode::Registry || e2e_config.harness.imports.is_empty() {
        return Ok(Vec::new());
    }
    render(&workload::parse(WORKLOADS)?, e2e_config)
}

/// Render the four apps for `routes`.
///
/// # Errors
/// If a parameter has no type in Python, or `[crates.e2e.harness]` lacks a setting.
pub fn render(routes: &[Route], e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>, BenchError> {
    let directory = PathBuf::from(e2e_config.effective_output()).join(DIRECTORY);
    let environment = environment()?;
    let template = |path: &str, context: minijinja::Value| -> Result<GeneratedFile, BenchError> {
        Ok(GeneratedFile {
            path: directory.join(path),
            content: environment.get_template(path)?.render(context)?,
            // JSON has no comments, so alef records these files in `.alef-ownership.toml`. alef does not
            // format them either: their templates have to be as poly formats them. ~keep
            generated_header: !path.ends_with(".json"),
        })
    };

    let python = settings(e2e_config, "python")?;
    let node = settings(e2e_config, "node")?;
    let ruby = settings(e2e_config, "ruby")?;
    let host = &e2e_config.harness.host;
    let python_routes = routes.iter().map(python_route).collect::<Result<Vec<_>, _>>()?;

    let gemfile = template("ruby/Gemfile", context! {})?;
    Ok(vec![
        template("rust/Cargo.toml", context! { name => RUST_APP })?,
        template(
            "rust/src/main.rs",
            context! { host, routes => routes.iter().map(rust_route).collect::<Vec<_>>() },
        )?,
        template("python/pyproject.toml", context! { python_version => PYTHON_VERSION })?,
        template(
            "python/app.py",
            context! { host, app => &python, routes => python_routes },
        )?,
        template("python/cold_import.py", context! { app => &python })?,
        template(
            "typescript/app.js",
            context! {
                host,
                app => &node,
                server_config => e2e_config.harness.server_config_factory_for_lang("node"),
                routes => routes.iter().map(javascript_route).collect::<Vec<_>>(),
            },
        )?,
        template("typescript/cold_import.js", context! { app => &node })?,
        template("typescript/package.json", context! { app => &node })?,
        // alef writes no header into a Gemfile, but recognises one that is there. ~keep
        GeneratedFile {
            content: format!("{}\n{}", hash::header(CommentStyle::Hash), gemfile.content),
            ..gemfile
        },
        template(
            "ruby/app.rb",
            context! { host, app => &ruby, routes => routes.iter().map(ruby_route).collect::<Vec<_>>() },
        )?,
        template("ruby/cold_import.rb", context! { app => &ruby })?,
        template(
            APP_LIST,
            context! { rust_app => RUST_APP, python_version => PYTHON_VERSION, workers => WORKERS },
        )?,
    ])
}

/// The settings of `[crates.e2e.harness]` that also hold for the app of a binding.
fn settings(e2e_config: &E2eConfig, language: &'static str) -> Result<minijinja::Value, BenchError> {
    let missing = |setting| BenchError::MissingSetting { language, setting };
    let harness = &e2e_config.harness;
    let import = harness.imports_for_lang(language).into_iter().next();
    Ok(context! {
        import => import.ok_or_else(|| missing("imports"))?,
        class => harness.app_class_for_lang(language).ok_or_else(|| missing("app_class"))?,
        run_method => harness.run_method_for_lang(language).ok_or_else(|| missing("run_method"))?,
    })
}

fn environment() -> Result<Environment<'static>, BenchError> {
    let mut environment = Environment::new();
    environment.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    // The default escapes values in templates named `*.js`, and these insert source code. ~keep
    environment.set_auto_escape_callback(|_| AutoEscape::None);
    environment.set_undefined_behavior(UndefinedBehavior::Strict);
    for (path, source) in [
        (
            "rust/Cargo.toml",
            include_str!("../templates/bench/rust/Cargo.toml.jinja"),
        ),
        (
            "rust/src/main.rs",
            include_str!("../templates/bench/rust/main.rs.jinja"),
        ),
        (
            "python/pyproject.toml",
            include_str!("../templates/bench/python/pyproject.toml.jinja"),
        ),
        ("python/app.py", include_str!("../templates/bench/python/app.py.jinja")),
        (
            "python/cold_import.py",
            include_str!("../templates/bench/python/cold_import.py.jinja"),
        ),
        (
            "typescript/app.js",
            include_str!("../templates/bench/typescript/app.js.jinja"),
        ),
        (
            "typescript/cold_import.js",
            include_str!("../templates/bench/typescript/cold_import.js.jinja"),
        ),
        (
            "typescript/package.json",
            include_str!("../templates/bench/typescript/package.json.jinja"),
        ),
        ("ruby/Gemfile", include_str!("../templates/bench/ruby/Gemfile.jinja")),
        ("ruby/app.rb", include_str!("../templates/bench/ruby/app.rb.jinja")),
        (
            "ruby/cold_import.rb",
            include_str!("../templates/bench/ruby/cold_import.rb.jinja"),
        ),
        (APP_LIST, include_str!("../templates/bench/apps.json.jinja")),
    ] {
        environment.add_template(path, source)?;
    }
    Ok(environment)
}

/// Whether the handler answers with something `RequestContext` in Rust and the typed handlers of the
/// bindings do not provide: the validated parameters or the body as it was sent.
fn reads_whole_request(route: &Route) -> bool {
    route.references().into_iter().any(|reference| {
        matches!(
            reference,
            Reference::Parameters | Reference::Parameter(_) | Reference::RawBodySize
        )
    })
}

/// The media type of the response, and the expression for its body.
fn response(syntax: &dyn Syntax, route: &Route) -> (bool, String) {
    match &route.respond {
        Response::Json(template) => (false, code::expression(syntax, template)),
        // A placeholder on its own would keep its type, which need not be a string. ~keep
        Response::Text(Template::Reference(reference)) => {
            (true, syntax.interpolate(&[Piece::Reference(reference.clone())]))
        }
        Response::Text(template) => (true, code::expression(syntax, template)),
    }
}

fn rust_route(route: &Route) -> minijinja::Value {
    let syntax = Rust {
        whole_request: reads_whole_request(route),
    };
    let (is_text, body) = response(&syntax, route);
    let body = match &route.respond {
        Response::Json(template) => code::rust_json_argument(&syntax, template),
        Response::Text(_) => body,
    };
    context! {
        method => route.method.variant(),
        verb => route.method.verb(),
        path => syntax.literal(&Value::from(route.path.as_str())),
        params_schema => route.parameter_schema.as_ref().map(code::rust_schema),
        request_schema => route.request_schema.as_ref().map(code::rust_schema),
        request_id => route.request_id,
        jwt_auth => jwt_auth(route, &syntax),
        compression => compression(route, &syntax),
        wait_ms => route.wait_ms,
        whole_request => syntax.whole_request,
        is_text,
        body,
    }
}

fn python_route(route: &Route) -> Result<minijinja::Value, BenchError> {
    let syntax = Python {
        parameters: route.parameters()?.into_keys().collect(),
    };
    let (is_text, body) = response(&syntax, route);
    Ok(context! {
        name => format!("{}_route", route.id.replace('-', "_")),
        verb => route.method.verb(),
        path => syntax.literal(&Value::from(route.path.as_str())),
        arguments => code::python_arguments(route)?,
        schema_name => code::python_schema_name(&route.id),
        request_schema => route.request_schema.as_ref().map(|schema| code::document(&syntax, schema)),
        request_id => route.request_id,
        jwt_auth => jwt_auth(route, &syntax),
        compression => compression(route, &syntax),
        wait_ms => route.wait_ms,
        is_text,
        body,
    })
}

fn javascript_route(route: &Route) -> minijinja::Value {
    let needs_builder = reads_whole_request(route)
        || route.parameter_schema.is_some()
        || route.request_schema.is_some()
        || route.request_id
        || route.jwt_auth.is_some()
        || route.compression.is_some();
    let syntax = JavaScript {
        core_request: needs_builder,
    };
    let (is_text, body) = response(&syntax, route);
    context! {
        method => route.method.variant(),
        verb => route.method.verb(),
        path => syntax.literal(&Value::from(route.path.as_str())),
        needs_builder,
        params_schema => route.parameter_schema.as_ref().map(|schema| code::document(&syntax, schema)),
        request_schema => route.request_schema.as_ref().map(|schema| code::document(&syntax, schema)),
        request_id => route.request_id,
        jwt_auth => jwt_auth(route, &syntax),
        compression => compression(route, &syntax),
        wait_ms => route.wait_ms,
        is_text,
        body,
    }
}

fn ruby_route(route: &Route) -> minijinja::Value {
    let (is_text, body) = response(&Ruby, route);
    context! {
        method => route.method.variant(),
        path => Ruby.literal(&Value::from(route.path.as_str())),
        params_schema => route.parameter_schema.as_ref().map(code::pretty),
        request_schema => route.request_schema.as_ref().map(code::pretty),
        request_id => route.request_id,
        // The setters of the Ruby binding take configuration as JSON text. ~keep
        jwt_auth => route.jwt_auth.as_ref().map(|jwt_auth| {
            code::pretty(&json!({
                "enabled": true,
                "secret": jwt_auth.secret,
                "algorithm": jwt_auth.algorithm,
                "leeway": 0
            }))
        }),
        compression => route.compression.as_ref().map(|compression| {
            code::pretty(&json!({
                "gzip": compression.gzip,
                "brotli": compression.brotli,
                "min_size": compression.min_size,
                "quality": compression.quality
            }))
        }),
        wait_ms => route.wait_ms,
        is_text,
        body,
    }
}

fn jwt_auth(route: &Route, syntax: &dyn Syntax) -> Option<minijinja::Value> {
    let jwt_auth = route.jwt_auth.as_ref()?;
    Some(context! {
        secret => syntax.literal(&Value::from(jwt_auth.secret.as_str())),
        algorithm => syntax.literal(&Value::from(jwt_auth.algorithm.as_str())),
    })
}

fn compression(route: &Route, syntax: &dyn Syntax) -> Option<minijinja::Value> {
    let compression = route.compression?;
    Some(context! {
        gzip => syntax.literal(&Value::from(compression.gzip)),
        brotli => syntax.literal(&Value::from(compression.brotli)),
        min_size => compression.min_size,
        quality => compression.quality,
    })
}
