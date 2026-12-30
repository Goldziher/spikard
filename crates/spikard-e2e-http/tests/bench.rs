//! The benchmark apps generated from `testing_data/bench/workloads.json`.
//!
//! These tests check the generated text. `tools/benchmark-harness` starts the apps and compares what they
//! answer with the workload file.

#![allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use alef::core::config::e2e::DependencyMode;
use alef::{E2eConfig, Extension, GeneratedFile, ResolvedCrateConfig};
use serde_json::{Value, json};
use spikard_e2e_http::E2eHttpExtension;
use spikard_e2e_http::bench::workload::{BenchError, parse};
use spikard_e2e_http::bench::{EMITTED_WITH, PYTHON_VERSION, render};

const APPS: [(&str, &str); 4] = [
    ("rust", "rust/src/main.rs"),
    ("python", "python/app.py"),
    ("typescript", "typescript/app.js"),
    ("ruby", "ruby/app.rb"),
];

fn repository(path: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn workloads() -> Value {
    serde_json::from_str(&repository("testing_data/bench/workloads.json")).expect("the workload file is JSON")
}

/// The harness settings of `alef.toml` that the apps use.
fn e2e_config() -> E2eConfig {
    let harness = serde_json::from_value(json!({
        "imports": ["spikard"],
        "app_class": "App",
        "run_method": "run",
        "host": "127.0.0.1",
        "overrides": {
            "node": { "imports": ["@spikard/node"] },
            "ruby": { "app_class": "Spikard::App" }
        }
    }))
    .expect("harness settings");
    E2eConfig {
        harness,
        ..E2eConfig::default()
    }
}

fn emit(language: &str, config: &E2eConfig) -> Vec<GeneratedFile> {
    E2eHttpExtension::new()
        .emit_e2e(&[], config, &ResolvedCrateConfig::default(), language, &[], &[])
        .expect("the apps render")
}

fn content<'files>(files: &'files [GeneratedFile], path: &str) -> &'files str {
    let path = Path::new("e2e/bench").join(path);
    files
        .iter()
        .find(|file| file.path == path)
        .map_or_else(|| panic!("{} is not generated", path.display()), |file| &file.content)
}

/// A workload file with one route.
fn one_route(route: &Value) -> String {
    json!({ "version": 1, "routes": [route], "workloads": [] }).to_string()
}

fn text_route(text: &str) -> Value {
    json!({ "id": "sample", "method": "GET", "path": "/sample", "handler": { "respond": { "text": text } } })
}

fn render_one(route: &Value) -> Vec<GeneratedFile> {
    let routes = parse(&one_route(route)).expect("a valid route");
    render(&routes, &e2e_config()).expect("the apps render")
}

fn rejection(route: &Value) -> BenchError {
    parse(&one_route(route)).expect_err("an invalid route")
}

#[test]
fn one_run_emits_all_four_apps_and_lists_them() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let list: Value = serde_json::from_str(content(&files, "apps.json")).expect("the list is JSON");
    let apps = list["apps"].as_array().expect("apps");
    let languages: Vec<&str> = apps.iter().filter_map(|app| app["language"].as_str()).collect();
    assert_eq!(languages, APPS.map(|(language, _)| language));

    for app in apps {
        // The last argument is the script, except in Rust, where cargo builds the command. ~keep
        let command = app["command"].as_array().expect("a command");
        let script = command.last().and_then(Value::as_str).expect("a program");
        let directory = app["directory"].as_str().expect("a directory");
        if directory == "rust" {
            let manifest = content(&files, "rust/Cargo.toml");
            let name = script.strip_prefix("target/release/").expect("a release build");
            assert!(manifest.contains(&format!("name = \"{name}\"")), "{manifest}");
            assert_eq!(app["cold_import"], Value::Null);
        } else {
            content(&files, &format!("{directory}/{script}"));
            let cold_import = app["cold_import"].as_array().and_then(|command| command.last());
            let cold_import = cold_import.and_then(Value::as_str).expect("a script");
            content(&files, &format!("{directory}/{cold_import}"));
        }
    }
}

#[test]
fn other_languages_emit_no_benchmark_app() {
    for language in ["python", "node", "ruby"] {
        assert_eq!(emit(language, &e2e_config()).len(), 0, "{language}");
    }
}

#[test]
fn registry_apps_and_projects_without_a_harness_get_no_benchmark_app() {
    let mut registry = e2e_config();
    registry.dep_mode = DependencyMode::Registry;
    assert_eq!(emit(EMITTED_WITH, &registry).len(), 0);
    assert_eq!(emit(EMITTED_WITH, &E2eConfig::default()).len(), 0);
}

#[test]
fn every_app_registers_every_route_once() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let workloads = workloads();
    let routes = workloads["routes"].as_array().expect("routes");
    assert!(routes.len() > 10, "{} routes", routes.len());
    for (language, path) in APPS {
        let code = content(&files, path);
        for route in routes {
            let path = route["path"].as_str().expect("a path");
            let registered = [format!("\"{path}\""), format!("'{path}'")]
                .iter()
                .map(|literal| code.matches(literal.as_str()).count())
                .sum::<usize>();
            assert_eq!(registered, 1, "{language} and {path}");
        }
        let registrations = match language {
            "rust" => code.matches("app.route(").count(),
            "python" => code.matches("\n@app.").count(),
            "typescript" => code.matches("async (request) =>").count() + code.matches("(_error, request) =>").count(),
            _ => code.matches("app.send(:register_route, ").count(),
        };
        assert_eq!(registrations, routes.len(), "{language}");
    }
}

#[test]
fn every_app_takes_its_port_from_the_environment_and_says_it_is_ready() {
    let files = emit(EMITTED_WITH, &e2e_config());
    for ((language, path), port) in APPS.into_iter().zip([
        r#"std::env::var("PORT")"#,
        r#"os.environ["PORT"]"#,
        "process.env.PORT",
        r#"ENV.fetch("PORT")"#,
    ]) {
        let code = content(&files, path);
        assert!(code.contains(port), "{language} does not read PORT");
        let ready = code.find("Benchmark app ready on 127.0.0.1:");
        assert!(ready.is_some(), "{language} prints no ready line");
    }
}

#[test]
fn the_schemas_reach_the_apps_unchanged() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let workloads = workloads();
    let schemas: Vec<&Value> = workloads["routes"]
        .as_array()
        .expect("routes")
        .iter()
        .flat_map(|route| [&route["parameter_schema"], &route["request_schema"]])
        .filter(|schema| !schema.is_null())
        .collect();
    assert_eq!(schemas.len(), 3);

    let rust = content(&files, "rust/src/main.rs");
    let ruby = content(&files, "ruby/app.rb");
    let rust: Vec<Value> = documents(rust, "r#\"", "\"#");
    let ruby: Vec<Value> = documents(ruby, "<<~'JSON')\n", "\nJSON\n");
    // The object literals are JSON, because poly has not formatted them yet. ~keep
    let javascript = content(&files, "typescript/app.js");
    let mut typescript = documents(javascript, ".paramsSchemaJson(", ")\n");
    typescript.extend(documents(javascript, ".requestSchemaJson(", ")\n"));
    for schema in schemas {
        assert!(rust.contains(schema), "rust lacks {schema}");
        assert!(ruby.contains(schema), "ruby lacks {schema}");
        assert!(typescript.contains(schema), "typescript lacks {schema}");
    }
}

/// The JSON documents between two delimiters.
fn documents(code: &str, start: &str, end: &str) -> Vec<Value> {
    code.split(start)
        .skip(1)
        .map(|rest| {
            let (document, _) = rest.split_once(end).expect("the end of a document");
            serde_json::from_str(document).unwrap_or_else(|error| panic!("{error}: {document}"))
        })
        .collect()
}

#[test]
fn python_declares_the_limits_of_every_parameter() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let code = content(&files, "python/app.py");
    for argument in [
        "id: int = Path()",
        "id: UUID = Path()",
        "limit: Annotated[int, ",
        "rating: Annotated[int, ",
        "price_min: Annotated[float, Ge(0)] = Query()",
        "search: Annotated[str, MinLen(1)] = Query()",
        r#"category: Literal["books", "music", "games"] = Query()"#,
        "in_stock: bool = Query()",
        "session: UUID = Query()",
        "since: date = Query()",
        "body: VALIDATED_SCHEMA = Body()",
        "body: bytes = Body()",
    ] {
        assert!(code.contains(argument), "the Python app lacks `{argument}`");
    }
    assert!(code.contains("Ge(1)") && code.contains("Le(100)") && code.contains("Le(5)"));
}

#[test]
fn every_app_waits_without_blocking_as_long_as_the_route_says() {
    let mut route = text_route("done");
    route["handler"]["wait_ms"] = json!(37);
    let files = render_one(&route);
    for ((language, path), wait) in APPS.into_iter().zip([
        "tokio::time::sleep(Duration::from_millis(37)).await",
        "await asyncio.sleep(37 / 1000)",
        "await sleep(37)",
        "sleep(37 / 1000.0)",
    ]) {
        assert!(content(&files, path).contains(wait), "{language} does not wait");
    }
}

#[test]
fn middleware_settings_reach_every_app() {
    let mut route = text_route("ok");
    route["request_id"] = json!({ "enabled": true });
    route["jwt_auth"] = json!({ "algorithm": "HS256", "secret": "k" });
    route["compression"] = json!({ "gzip": true, "brotli": false, "min_size": 256, "quality": 6 });
    let files = render_one(&route);
    // Each call is complete, because an argument that is missing stops the app when it starts.
    for ((language, path), settings) in APPS.into_iter().take(3).zip([
        [
            ".request_id(true)",
            ".jwt_auth( JwtConfig::from_secret(\"k\") .with_algorithm(JwtAlgorithm::Hs256) )",
            ".compression(CompressionConfig { gzip: true, brotli: false, min_size: 256, quality: 6, })",
        ],
        [
            "\"request_id\": True,",
            "\"jwt_auth\": JwtConfig(key=JwtKeySource.secret(\"k\")),",
            "\"compression\": CompressionConfig( gzip=True, brotli=False, min_size=256, quality=6 ),",
        ],
        [
            ".requestId(true)",
            ".jwtAuth({ key: { type: \"secret\", secret: \"k\" } })",
            ".compression({ gzip: true, brotli: false, minSize: 256, quality: 6, })",
        ],
    ]) {
        let code: Vec<&str> = content(&files, path).split_whitespace().collect();
        let code = code.join(" ");
        for setting in settings {
            assert!(code.contains(setting), "{language} lacks `{setting}`:\n{code}");
        }
    }

    let ruby = content(&files, "ruby/app.rb");
    assert!(ruby.contains("builder.request_id(true)"), "{ruby}");
    for (setter, expected) in [
        (
            "jwt_auth",
            json!({ "algorithm": "HS256", "key": { "type": "secret", "secret": "k" } }),
        ),
        (
            "compression",
            json!({ "gzip": true, "brotli": false, "min_size": 256, "quality": 6 }),
        ),
    ] {
        let settings = documents(ruby, &format!("builder.{setter}(<<~'JSON')\n"), "\nJSON\n");
        assert_eq!(settings, [expected], "{setter}");
    }
}

#[test]
fn the_rust_app_reads_every_part_of_a_request_from_its_context() {
    for (response, expected) in [
        (json!({ "json": "${body}" }), "json(ctx.body_value()?)"),
        (
            json!({ "json": "${body.a.b}" }),
            r#"json(&ctx.body_value()?["a"]["b"])"#,
        ),
        (
            json!({ "json": "${raw_body.size}" }),
            "json(&json!(ctx.data().body().len()))",
        ),
        (json!({ "json": "${params}" }), "json(params(&ctx))"),
        (json!({ "json": "${params.id}" }), r#"json(&params(&ctx)["id"])"#),
        (
            json!({ "text": "${params.id}" }),
            r#"text(format!("{}", plain(&params(&ctx)["id"])))"#,
        ),
        (
            json!({ "text": "${query.n}" }),
            r#"text(format!("{}", plain(&ctx.query_value()["n"])))"#,
        ),
        (
            json!({ "text": "${raw_body.size}" }),
            r#"text(format!("{}", ctx.data().body().len()))"#,
        ),
    ] {
        let mut route = text_route("");
        route["path"] = json!("/sample/{id:int}");
        route["handler"]["respond"] = response;
        let files = render_one(&route);
        let code = content(&files, "rust/src/main.rs");
        assert!(code.contains(expected), "no `{expected}` in:\n{code}");
        assert_eq!(code.matches("|ctx: RequestContext| async move {").count(), 1, "{code}");
    }
}

/// Shows only that every template follows the workload file. That a wrong response is refused is tested in
/// `tools/benchmark-harness/tests/harness/smoke.rs`, with the reference app and not with these ones.
#[test]
fn a_different_response_changes_every_app() {
    let (hello, bye) = (
        render_one(&text_route("Hello, ${query.n}")),
        render_one(&text_route("Bye, ${query.n}")),
    );
    for (language, path) in APPS {
        assert!(content(&hello, path).contains("Hello, "), "{language}");
        assert!(content(&bye, path).contains("Bye, "), "{language}");
        assert!(!content(&bye, path).contains("Hello, "), "{language}");
    }
}

#[test]
fn text_is_escaped_for_each_language() {
    let files = render_one(&text_route("a \"b\" \\ `c` #{d} {e} ${query.n}"));
    for ((language, path), expected) in APPS.into_iter().zip([
        r#"format!("a \"b\" \\ `c` #{{d}} {{e}} {}""#,
        r#"f"a \"b\" \\ `c` #{{d}} {{e}} {n}""#,
        r#"`a "b" \\ \`c\` #{d} {e} ${request.query.n}`"#,
        r#""a \"b\" \\ `c` \#{d} {e} #{request["query_params"]["n"]}""#,
    ]) {
        let code = content(&files, path);
        assert!(code.contains(expected), "{language}:\n{code}");
    }
}

#[test]
fn an_unknown_field_is_an_error() {
    let mut route = text_route("ok");
    route["cors"] = json!({});
    assert!(matches!(rejection(&route), BenchError::Parse(_)));

    // The Python and TypeScript apps rely on the default algorithm, so another one must not be ignored. ~keep
    let mut route = text_route("ok");
    route["jwt_auth"] = json!({ "algorithm": "HS512", "secret": "k" });
    assert!(matches!(rejection(&route), BenchError::Parse(_)));

    let mut route = text_route("ok");
    route["handler"]["respond"] = json!({ "xml": "ok" });
    assert!(matches!(rejection(&route), BenchError::Parse(_)));
}

#[test]
fn an_unknown_placeholder_is_an_error() {
    for text in [
        "${n}",
        "${query}",
        "${query.a.b}",
        "${raw_body}",
        "${raw_body.hash}",
        "${body.A-B}",
        "${query.n",
    ] {
        let error = rejection(&text_route(text));
        assert!(
            matches!(error, BenchError::UnknownPlaceholder { .. }),
            "{text}: {error}"
        );
    }
}

#[test]
fn a_parameter_that_was_not_declared_is_an_error() {
    let error = rejection(&text_route("${params.id}"));
    assert!(matches!(error, BenchError::UndeclaredParameter { .. }), "{error}");
}

#[test]
fn a_parameter_python_cannot_declare_is_an_error() {
    let mut route = text_route("ok");
    route["parameter_schema"] = json!({
        "type": "object",
        "properties": { "page": { "type": "integer", "multipleOf": 2, "source": "query" } },
        "required": ["page"]
    });
    let routes = parse(&one_route(&route)).expect("the schema itself is valid");
    let error = render(&routes, &e2e_config()).expect_err("no such constraint");
    assert!(error.to_string().contains("multipleOf"), "{error}");

    route["parameter_schema"]["required"] = json!([]);
    assert!(matches!(rejection(&route), BenchError::Parameter { .. }));

    let mut route = text_route("ok");
    route["path"] = json!("/sample/{id:hex}");
    assert!(matches!(rejection(&route), BenchError::Parameter { .. }));
}

#[test]
fn duplicate_routes_and_other_versions_are_errors() {
    let route = text_route("ok");
    let twice = json!({ "version": 1, "routes": [route, route], "workloads": [] }).to_string();
    assert!(matches!(parse(&twice), Err(BenchError::DuplicateRoute(id)) if id == "sample"));
    let newer = json!({ "version": 2, "routes": [route], "workloads": [] }).to_string();
    assert!(matches!(parse(&newer), Err(BenchError::Version { found: 2 })));
}

#[test]
fn a_missing_harness_setting_is_an_error() {
    let mut config = e2e_config();
    config.harness.run_method = None;
    let error = render(&[], &config).expect_err("no run method");
    assert!(error.to_string().contains("run_method"), "{error}");
}

#[test]
fn only_json_files_go_without_a_header() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let without: BTreeSet<_> = files
        .iter()
        .filter(|file| !file.carries_alef_marker())
        .map(|file| file.path.display().to_string())
        .collect();
    assert_eq!(
        without.into_iter().collect::<Vec<_>>(),
        ["e2e/bench/apps.json", "e2e/bench/typescript/package.json"]
    );
}

/// Python and TypeScript are built with the release profile of the workspace. The crate of the Ruby binding is
/// outside of it and has no profile, so its build command sets the same one. Any difference between the baseline
/// and a binding would show up as overhead of that binding.
#[test]
fn the_rust_app_is_built_like_the_bindings() {
    let files = emit(EMITTED_WITH, &e2e_config());
    let profile = |manifest: &str| -> BTreeSet<String> {
        manifest
            .split_once("[profile.release]\n")
            .expect("a release profile")
            .1
            .lines()
            .take_while(|line| !line.trim().is_empty())
            .map(str::to_owned)
            .collect()
    };
    let expected = profile(&repository("Cargo.toml"));
    assert!(!expected.is_empty());
    assert_eq!(profile(content(&files, "rust/Cargo.toml")), expected);

    let readme = repository("tools/benchmark-harness/README.md");
    let ruby_build = readme
        .split("\n\n")
        .flat_map(|block| block.split("\n("))
        .find(|command| command.contains("rake compile"))
        .expect("a build command");
    for setting in &expected {
        let (name, value) = setting.split_once(" = ").expect("a setting");
        let name = name.replace('-', "_").to_uppercase();
        let variable = format!("CARGO_PROFILE_RELEASE_{name}={} ", value.trim_matches('"'));
        assert!(ruby_build.contains(&variable), "`{variable}` is not in: {ruby_build}");
    }
}

#[test]
fn the_python_app_is_pinned_to_the_version_mise_installs() {
    let pinned = format!("\npython = \"{PYTHON_VERSION}.");
    assert!(repository("mise.toml").contains(&pinned), "mise.toml has no {pinned}");
    let files = emit(EMITTED_WITH, &e2e_config());
    let manifest = content(&files, "python/pyproject.toml");
    assert!(
        manifest.contains(&format!("requires-python = \"=={PYTHON_VERSION}.*\"")),
        "{manifest}"
    );
}
