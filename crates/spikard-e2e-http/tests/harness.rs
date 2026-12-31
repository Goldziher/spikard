//! Checks over the whole fixture corpus: the behaviour vocabulary is closed, every harness can be
//! generated, and no harness is told what a test expects. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use alef::e2e::fixture::HttpFixture;
use alef::{E2eConfig, Extension, Fixture, FixtureGroup, ResolvedCrateConfig, group_fixtures, load_fixtures};
use serde_json::{Value, json};
use spikard_e2e_http::E2eHttpExtension;
use spikard_e2e_http::behaviour::{Behaviour, Catalogue, EchoSource, Feature};
use spikard_e2e_http::capability::{Capability, Gaps, HARNESS_LANGUAGES, drives};
use spikard_e2e_http::error::HarnessError;
use spikard_e2e_http::harness::{Plan, plan, unknown_path_satisfies};
use spikard_e2e_http::middleware::MIDDLEWARE;

const ABSENT: &str = "<<absent>>";
const GO_MODULE: &str = "github.com/Goldziher/spikard/packages/go";

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn groups() -> Vec<FixtureGroup> {
    group_fixtures(&load_fixtures(&fixtures_dir()).expect("fixtures load"))
}

fn catalogue() -> Catalogue {
    Catalogue::load(&fixtures_dir()).expect("every fixture uses the closed vocabulary")
}

fn plan_corpus(language: &str) -> Plan {
    plan(language, &groups(), &catalogue(), &Gaps::load().expect("gap list")).expect("the corpus can be planned")
}

/// The languages whose binding can run a server, and whose harness therefore gets routes.
fn serving_languages() -> impl Iterator<Item = &'static str> {
    HARNESS_LANGUAGES
        .into_iter()
        .filter(|language| drives(language, Capability::ServeHttp))
}

fn e2e_config() -> E2eConfig {
    let mut config = E2eConfig {
        fixtures: fixtures_dir().display().to_string(),
        ..E2eConfig::default()
    };
    config.harness.imports = vec!["spikard".to_owned()];
    "content".clone_into(&mut config.harness.response_body_field);
    let go = serde_json::from_value(json!({ "module": GO_MODULE })).expect("call override");
    config.call.overrides.insert("go".to_owned(), go);
    config
}

fn emit(language: &str, groups: &[FixtureGroup], config: &E2eConfig) -> anyhow::Result<Vec<alef::GeneratedFile>> {
    E2eHttpExtension::new().emit_e2e(groups, config, &ResolvedCrateConfig::default(), language, &[], &[])
}

/// The content of the files that make up the server. A suite with tests of its own emits them next to the
/// harness, and they name every fixture whether or not the harness has its route.
fn harness_content(files: Vec<alef::GeneratedFile>) -> String {
    let holds_tests = |dir: &Path| dir.ends_with("tests") || dir.ends_with("spec");
    // The C# suite keeps its tests in the directory of its server. ~keep
    let csharp_tests = ["FixtureRequest.cs", "FixtureTests.cs", "requests.json"];
    files
        .into_iter()
        .filter(|file| !file.path.parent().is_some_and(holds_tests))
        .filter(|file| !csharp_tests.iter().any(|name| file.path.ends_with(name)))
        .map(|file| file.content)
        .collect()
}

/// A group with one fixture in category `invented`, and the catalogue that describes it.
fn sample(fixture: &Value) -> (Vec<FixtureGroup>, Catalogue) {
    let parsed: Fixture = serde_json::from_value(fixture.clone()).expect("sample fixture");
    let mut catalogue = Catalogue::default();
    catalogue
        .add_file(&PathBuf::from("sample.json"), &json!([fixture]).to_string())
        .expect("sample behaviour");
    (group_fixtures(&[parsed]), catalogue)
}

fn sample_fixture(behaviour: &Value) -> Value {
    json!({
        "id": "invented_sample",
        "category": "invented",
        "description": "A sample",
        "behaviour": behaviour,
        "http": {
            "handler": { "route": "/", "method": "GET" },
            "request": { "method": "GET", "path": "/" },
            "expected_response": { "status_code": 200 }
        }
    })
}

fn schema() -> Value {
    let text = std::fs::read_to_string(fixtures_dir().join("schema.json")).expect("fixtures/schema.json");
    serde_json::from_str(&text).expect("schema is JSON")
}

fn corpus_files() -> Vec<(PathBuf, Value)> {
    std::fs::read_dir(fixtures_dir())
        .expect("fixtures directory")
        .map(|entry| entry.expect("directory entry").path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
        .filter(|path| !path.ends_with("schema.json"))
        .map(|path| {
            let text = std::fs::read_to_string(&path).expect("fixture file");
            let value = serde_json::from_str(&text).expect("fixture JSON");
            (path, value)
        })
        .collect()
}

fn kinds(value: &Value) -> BTreeSet<String> {
    match value {
        Value::Object(map) => {
            let own = map
                .get("kind")
                .and_then(|kind| kind.get("const"))
                .and_then(Value::as_str)
                .map(str::to_owned);
            own.into_iter().chain(map.values().flat_map(kinds)).collect()
        }
        Value::Array(items) => items.iter().flat_map(kinds).collect(),
        _ => BTreeSet::new(),
    }
}

#[test]
fn schema_accepts_the_corpus() {
    let validator = jsonschema::validator_for(&schema()).expect("valid schema");
    for (path, fixtures) in corpus_files() {
        let errors: Vec<String> = validator
            .iter_errors(&fixtures)
            .map(|error| format!("{}: {error}", error.instance_path()))
            .collect();
        assert!(errors.is_empty(), "{}: {errors:#?}", path.display());
    }
}

#[test]
fn schema_rejects_an_unknown_behaviour() {
    let validator = jsonschema::validator_for(&schema()).expect("valid schema");
    assert!(validator.is_valid(&json!([sample_fixture(&json!({ "kind": "fixed" }))])));
    assert!(!validator.is_valid(&json!([sample_fixture(&json!({ "kind": "improvise" }))])));
}

#[test]
fn schema_and_code_agree_on_the_behaviour_kinds() {
    let expected: BTreeSet<String> = Behaviour::KINDS.iter().map(|&kind| kind.to_owned()).collect();
    assert_eq!(kinds(&schema()), expected);
}

#[test]
fn schema_and_code_agree_on_the_features() {
    let schema = schema();
    let features = schema
        .pointer("/$defs/fixture/properties/features/items/enum")
        .and_then(Value::as_array)
        .expect("feature enum");
    for feature in features {
        serde_json::from_value::<Feature>(feature.clone()).expect("the code knows every feature in the schema");
    }
}

/// Whether the fixture's handler gives the expected answer without any help from the framework.
///
/// A handler that raises, streams, or reads a hook or a dependency cannot answer at all without it. ~keep
fn handler_alone_answers(behaviour: &Behaviour, http: &HttpFixture) -> bool {
    let request = &http.request;
    let (status, headers, body) = match behaviour {
        Behaviour::Fixed { status, body, headers }
        | Behaviour::Sleep {
            status, body, headers, ..
        } => (status, headers, body.clone()),
        Behaviour::Echo {
            from: EchoSource::Body,
            status,
            headers,
        } => (status, headers, request.body.clone()),
        Behaviour::Echo { status, headers, .. } => {
            // The handler has the text of the request, so it cannot turn `"0123"` into 123. ~keep
            let expected = http.expected_response.body.clone().unwrap_or_default();
            let sent = serde_json::to_string(request).expect("request is JSON");
            let copied = expected.as_object().is_some_and(|fields| {
                fields
                    .values()
                    .all(|value| value.as_str().is_some_and(|text| sent.contains(text)))
            });
            (status, headers, copied.then_some(expected))
        }
        Behaviour::Raise { .. }
        | Behaviour::Stream { .. }
        | Behaviour::RecordHook { .. }
        | Behaviour::ReadDependency { .. } => return false,
    };
    let headers: BTreeMap<String, &String> = headers
        .iter()
        .map(|(name, value)| (name.to_lowercase(), value))
        .collect();
    let expected = &http.expected_response;
    expected.status_code == *status
        && (expected.body.is_none() || expected.body == body)
        && expected
            .headers
            .iter()
            .filter(|(_, value)| *value != ABSENT)
            .all(|(name, value)| headers.get(&name.to_lowercase()) == Some(&value))
}

#[test]
fn every_category_has_a_negative_control_only_the_framework_can_answer() {
    let catalogue = catalogue();
    let plans: Vec<Plan> = HARNESS_LANGUAGES.into_iter().map(plan_corpus).collect();
    for group in groups() {
        if group.fixtures.iter().all(|fixture| fixture.http.is_none()) {
            continue;
        }
        let controls: Vec<_> = group
            .fixtures
            .iter()
            .filter(|fixture| fixture.tags.iter().any(|tag| tag == "negative-control"))
            .collect();
        assert!(
            !controls.is_empty(),
            "category `{}` has no negative control",
            group.category
        );
        for control in controls {
            let http = control.http.as_ref().expect("a control is an HTTP fixture");
            // The old handler sent every expected header back as written, so it answered `<<absent>>` with a
            // header of that value and could not satisfy an absence assertion. ~keep
            assert!(
                http.expected_response.headers.values().any(|value| value == ABSENT),
                "{} has no header a replaying handler would leak",
                control.id
            );
            let behaviour = catalogue
                .get(&control.id)
                .and_then(|spec| spec.behaviour.as_ref())
                .expect("behaviour");
            // Without a route in any harness there is no answer. Once a binding closes the gap, the
            // category needs a control that shows the framework's work. ~keep
            let has_no_route = plans.iter().all(|plan| plan.undriven.contains(&control.id));
            assert!(
                has_no_route || !handler_alone_answers(behaviour, http),
                "the handler of {} gives the expected answer by itself",
                control.id
            );
        }
    }
}

#[test]
fn a_control_that_returns_its_expectation_is_recognized() {
    let answers = |expected: Value| {
        let mut fixture = sample_fixture(&json!({ "kind": "fixed", "body": { "ok": true } }));
        fixture["http"]["expected_response"] = expected;
        let (groups, catalogue) = sample(&fixture);
        let behaviour = catalogue.get("invented_sample").and_then(|spec| spec.behaviour.clone());
        let http = groups[0].fixtures[0].http.as_ref().expect("http");
        handler_alone_answers(&behaviour.expect("behaviour"), http)
    };
    let gone = json!({ "x-gone": ABSENT });
    assert!(answers(
        json!({ "status_code": 200, "body": { "ok": true }, "headers": gone })
    ));
    assert!(!answers(json!({ "status_code": 401, "headers": gone })));
    assert!(!answers(json!({ "status_code": 200, "body": { "ok": false } })));
    assert!(!answers(
        json!({ "status_code": 200, "headers": { "content-encoding": "gzip" } })
    ));
}

#[test]
fn no_fixture_without_a_route_is_satisfied_by_an_unknown_path() {
    let groups = groups();
    let fixtures: BTreeMap<&str, &Fixture> = groups
        .iter()
        .flat_map(|group| &group.fixtures)
        .map(|fixture| (fixture.id.as_str(), fixture))
        .collect();
    for language in HARNESS_LANGUAGES {
        let plan = plan_corpus(language);
        assert!(!plan.undriven.is_empty(), "{language} has gaps");
        for id in &plan.undriven {
            let http = fixtures[id.as_str()].http.as_ref().expect("http");
            assert!(
                !unknown_path_satisfies(&http.expected_response),
                "{language}: {id} passes without a route"
            );
        }
    }
}

#[test]
fn a_fixture_that_passes_without_its_route_stops_generation() {
    let mut fixture = sample_fixture(&json!({ "kind": "fixed" }));
    fixture["features"] = json!(["openapi"]);
    fixture["http"]["expected_response"] = json!({ "status_code": 404 });
    let (groups, catalogue) = sample(&fixture);
    let list = json!({
        "contract_suites": {},
        "gaps": [{ "capability": "openapi", "categories": ["invented"], "bindings": ["go"], "reason": "sample" }]
    });
    let gaps = Gaps::parse(&list.to_string()).expect("gap list");
    let error = plan("go", &groups, &catalogue, &gaps).expect_err("any path answers 404");
    assert!(matches!(error, HarnessError::SatisfiedWithoutRoute { .. }), "{error}");
}

#[test]
fn no_generated_file_reads_the_expected_response() {
    let (groups, config) = (groups(), e2e_config());
    for language in HARNESS_LANGUAGES {
        let files = emit(language, &groups, &config).expect("harness renders");
        assert!(!files.is_empty(), "{language} emits a harness");
        for file in files {
            assert!(
                !file.content.contains("expected_response"),
                "{} mentions the expected response",
                file.path.display()
            );
        }
    }
}

#[test]
fn every_planned_route_reaches_the_harness() {
    let (groups, config) = (groups(), e2e_config());
    for language in HARNESS_LANGUAGES {
        let plan = plan_corpus(language);
        assert_eq!(
            plan.routes.is_empty(),
            !drives(language, Capability::ServeHttp),
            "{language} registers routes if its binding serves"
        );
        let output = harness_content(emit(language, &groups, &config).expect("harness renders"));
        for route in &plan.routes {
            // The Swift payload is split into chunks, which may cut through an id. ~keep
            assert!(
                language == "swift" || output.contains(&route.id),
                "{language} harness lacks {}",
                route.id
            );
        }
    }
}

#[test]
fn a_harness_names_no_fixture_without_a_route() {
    let groups: Vec<_> = groups()
        .into_iter()
        .filter(|group| group.category == "lifecycle_hooks")
        .collect();
    let ids: Vec<_> = groups
        .iter()
        .flat_map(|group| &group.fixtures)
        .filter(|fixture| fixture.http.is_some())
        .map(|fixture| fixture.id.as_str())
        .collect();
    assert!(!ids.is_empty());
    for language in HARNESS_LANGUAGES {
        let output = harness_content(emit(language, &groups, &e2e_config()).expect("harness renders"));
        assert!(!output.is_empty(), "{language} emits a harness");
        for id in &ids {
            assert!(!output.contains(id), "{language} names {id}, which has no route");
        }
    }
}

#[test]
fn every_harness_implements_the_behaviours_it_receives() {
    let (groups, config) = (groups(), e2e_config());
    for language in HARNESS_LANGUAGES {
        let files = emit(language, &groups, &config)
            .expect("harness renders")
            .into_iter()
            .filter(|file| file.path.extension().is_none_or(|ext| ext != "json"))
            .collect();
        let output = harness_content(files);
        let received: BTreeSet<String> = plan_corpus(language)
            .routes
            .iter()
            .filter_map(|route| route.payload["behaviour"]["kind"].as_str().map(str::to_owned))
            .collect();
        for kind in received {
            let spelled = [
                format!("\"{kind}\":"),
                format!("\"{kind}\" =>"),
                format!("\"{kind}\" ->"),
                format!("\"{kind}\"\n"),
                format!("'{kind}':"),
                format!("'{kind}' =>"),
                format!("'{kind}')"),
                format!("'{kind}',"),
                format!("\n  {kind}: async"),
                format!("\"kind\" => \"{kind}\""),
            ];
            assert!(
                spelled.iter().any(|form| output.contains(form)),
                "{language} does not implement `{kind}`"
            );
        }
    }
}

#[test]
fn lifecycle_hook_fixtures_get_no_route_without_a_hook_api() {
    let groups = groups();
    let hooks = groups
        .iter()
        .find(|group| group.category == "lifecycle_hooks")
        .expect("lifecycle_hooks fixtures");
    for language in HARNESS_LANGUAGES {
        let plan = plan_corpus(language);
        for fixture in hooks.fixtures.iter().filter(|fixture| fixture.http.is_some()) {
            assert!(
                plan.undriven.contains(&fixture.id) && plan.routes.iter().all(|route| route.id != fixture.id),
                "{language} registers {} without running its hooks",
                fixture.id
            );
        }
    }
}

#[test]
fn an_undeclared_gap_stops_generation() {
    let (groups, catalogue) = sample(&sample_fixture(
        &json!({ "kind": "record_hook", "hooks": ["onRequest"] }),
    ));
    for language in serving_languages() {
        let error = plan(language, &groups, &catalogue, &Gaps::load().expect("gap list")).expect_err("no hook API");
        assert!(
            matches!(
                error,
                HarnessError::UndeclaredGap {
                    capability: Capability::LifecycleHooks,
                    ..
                }
            ),
            "{language}: {error}"
        );
    }
}

#[test]
fn emit_returns_the_undeclared_gap_as_an_error() {
    let dir = std::env::temp_dir().join(format!("spikard-e2e-http-gap-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    let fixture = sample_fixture(&json!({ "kind": "read_dependency", "keys": ["db"] }));
    std::fs::write(dir.join("invented.json"), json!([fixture]).to_string()).expect("fixture file");
    let groups = group_fixtures(&load_fixtures(&dir).expect("sample loads"));
    let config = E2eConfig {
        fixtures: dir.display().to_string(),
        ..e2e_config()
    };

    let results: Vec<_> = HARNESS_LANGUAGES
        .iter()
        .map(|language| (language, emit(language, &groups, &config).map(|files| files.len())))
        .collect();
    std::fs::remove_dir_all(&dir).expect("clean up");

    for (language, result) in results {
        let message = result.expect_err("no dependency API").to_string();
        assert!(message.contains("dependency_injection"), "{language}: {message}");
    }
}

#[test]
fn an_unknown_language_is_an_error() {
    let error = emit("cobol", &groups(), &e2e_config()).expect_err("no such harness");
    assert!(error.to_string().contains("no harness for `cobol`"), "{error}");
}

#[test]
fn a_closed_gap_must_leave_the_list() {
    let list = json!({
        "contract_suites": {},
        "gaps": [{ "capability": "cors", "categories": ["cors"], "bindings": ["go"], "reason": "stale" }]
    });
    let error = Gaps::parse(&list.to_string()).expect_err("cors is driven");
    assert!(matches!(error, HarnessError::StaleGap { .. }), "{error}");
}

#[test]
fn every_recorded_gap_is_hit_by_a_fixture() {
    let hit: BTreeSet<_> = HARNESS_LANGUAGES
        .iter()
        .flat_map(|language| plan_corpus(language).gaps)
        .collect();
    let recorded: BTreeSet<_> = Gaps::load().expect("gap list").iter().cloned().collect();
    assert_eq!(recorded, hit);
}

#[test]
fn echoing_parameters_needs_declared_parameters() {
    let (groups, catalogue) = sample(&sample_fixture(&json!({ "kind": "echo", "from": "params" })));
    let error = plan("python", &groups, &catalogue, &Gaps::load().expect("gap list")).expect_err("nothing to echo");
    assert!(matches!(error, HarnessError::EchoWithoutParameters { .. }), "{error}");
}

#[test]
fn a_route_carries_the_configuration_and_the_behaviour() {
    let mut fixture = sample_fixture(&json!({ "kind": "echo", "from": "params" }));
    fixture["http"]["handler"] = json!({
        "route": "/items/{id}",
        "method": "get",
        "body_schema": { "type": "object" },
        "parameters": {
            "path": { "id": { "type": "integer" } },
            "query": { "limit": { "type": "integer", "default": 10 }, "q": { "type": "string", "required": true } }
        },
        "middleware": {
            "authorization": { "required_role": "admin" },
            "rate_limit": { "requests": 1, "burst": 2, "warmup_requests": 2 },
            "body_limit": { "max_bytes": 64 }
        }
    });
    let (groups, catalogue) = sample(&fixture);
    let plan = plan("python", &groups, &catalogue, &Gaps::load().expect("gap list")).expect("python drives this");
    let payload = &plan.routes[0].payload;
    let text = |value: &Value| -> Value { serde_json::from_str(value.as_str().expect("JSON text")).expect("JSON") };

    assert_eq!(payload["method"], "GET");
    assert_eq!(text(&payload["request_schema_json"]), json!({ "type": "object" }));
    assert_eq!(
        text(&payload["params_schema_json"]),
        json!({
            "type": "object",
            "properties": {
                "id": { "type": "integer", "source": "path" },
                "limit": { "type": "integer", "default": 10, "source": "query" },
                "q": { "type": "string", "source": "query" }
            },
            "required": ["id", "q"]
        })
    );
    assert_eq!(
        text(&payload["middleware"]["rate_limit"]),
        json!({ "requests": 1, "burst": 2 })
    );
    assert_eq!(
        text(&payload["middleware"]["authorization"]),
        json!({
            "required_roles": ["admin"],
            "required_scopes": [],
            "required_permissions": [],
            "require_all": true
        })
    );
    assert_eq!(payload["middleware"]["body_limit"], 64);
    assert_eq!(
        payload["behaviour"],
        json!({ "kind": "echo", "from": "validated_params", "status": 200, "headers": {} })
    );
    assert_eq!(EchoSource::Params.request_key(), "validated_params");
}

#[test]
fn ruby_specs_check_header_tokens() {
    let mut fixture = sample_fixture(&json!({ "kind": "fixed" }));
    fixture["http"]["expected_response"]["headers"] =
        json!({ "x-gone": "<<absent>>", "x-here": "<<present>>", "x-id": "<<uuid>>", "x-plain": "yes" });
    let (groups, _) = sample(&fixture);
    let dir = std::env::temp_dir().join(format!("spikard-e2e-http-ruby-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    std::fs::write(dir.join("invented.json"), json!([fixture]).to_string()).expect("fixture file");
    let config = E2eConfig {
        fixtures: dir.display().to_string(),
        ..e2e_config()
    };
    let files = emit("ruby", &groups, &config);
    std::fs::remove_dir_all(&dir).expect("clean up");

    let files = files.expect("ruby suite");
    let spec = files
        .iter()
        .find(|file| file.path.ends_with("invented_spec.rb"))
        .expect("spec for the category");
    for assertion in [
        "expect(response['x-gone']).to be_nil",
        "expect(response['x-here']).not_to be_nil",
        "expect(response['x-id']).to match(",
        "expect(response['x-plain']).to eq('yes')",
    ] {
        assert!(
            spec.content.contains(assertion),
            "missing {assertion}:\n{}",
            spec.content
        );
    }
}

/// The files a language emits for one group whose fixtures say nothing about middleware, so that what they
/// contain is the template and not fixture data.
fn harness_files(language: &str) -> Vec<alef::GeneratedFile> {
    let groups: Vec<_> = groups()
        .into_iter()
        .filter(|group| group.category == "path_params")
        .collect();
    assert_eq!(groups.len(), 1);
    emit(language, &groups, &e2e_config()).expect("harness renders")
}

fn harness_code(language: &str) -> String {
    harness_files(language).into_iter().map(|file| file.content).collect()
}

#[test]
fn harnesses_import_the_package_entry_point_only() {
    for (language, import, internal) in [
        (
            "python",
            "from spikard import (",
            &["_spikard", "spikard.service", "_internal"][..],
        ),
        // `/service` is an export of the package, and the only one with a `RouteBuilder`. ~keep
        (
            "node",
            "from 'spikard';",
            &["_servicePkg", "service.cjs", "app.cjs", "index.js"][..],
        ),
        (
            "ruby",
            "require \"spikard\"",
            &["require \"spikard/", "require 'spikard/"][..],
        ),
        (
            "php",
            "use Spikard\\App;\n",
            &["app_run", "app_into_router", "app_config_json", "/src/"][..],
        ),
        (
            "elixir",
            "alias Spikard.App\n",
            &["Spikard.Native", ":spikard_nif", "Spikard.Internal"][..],
        ),
        (
            "go",
            "\"github.com/Goldziher/spikard/packages/go\"\n",
            &["import \"C\"", "\"unsafe\"", "spikard/packages/go/"][..],
        ),
        (
            "java",
            // The name stands for the package that `alef.toml` sets. ~keep
            "import unconfigured.alef.*;\n",
            &["import static unconfigured.alef", "NativeLib", "java.lang.foreign"][..],
        ),
        (
            "kotlin",
            "import unconfigured.alef.*\n",
            &["NativeLib", "java.lang.foreign", "registerApp(", "Callable"][..],
        ),
    ] {
        let code = harness_code(language);
        assert!(code.contains(import), "{language} harness lacks `{import}`");
        for module in internal {
            assert!(!code.contains(module), "{language} harness reaches into `{module}`");
        }
    }
}

#[test]
fn no_harness_implements_protocol_behaviour() {
    for language in HARNESS_LANGUAGES {
        let code = harness_content(harness_files(language)).to_lowercase();
        for term in ["access-control", "preflight", "retry-after", "www-authenticate"] {
            assert!(!code.contains(term), "{language} harness handles `{term}` itself");
        }
    }
}

#[test]
fn every_harness_applies_every_middleware_it_receives() {
    for language in serving_languages() {
        let code = harness_content(harness_files(language));
        let received: BTreeSet<String> = plan_corpus(language)
            .routes
            .iter()
            .filter_map(|route| route.payload["middleware"].as_object())
            .flat_map(|middleware| middleware.keys().cloned())
            .collect();
        assert!(received.contains("cors"), "{language} receives the CORS fixtures");
        if language == "python" {
            // `App.add_route` takes the names as they are and rejects one it does not know. ~keep
            assert!(code.contains("middleware=_middleware(_route)"));
            continue;
        }
        for name in received {
            assert!(code.contains(&name), "{language} harness ignores `{name}`");
        }
    }
}

#[test]
fn cors_fixtures_need_their_cors_block() {
    let (groups, catalogue) = (groups(), catalogue());
    let mut checked = 0;
    for fixture in groups.iter().flat_map(|group| &group.fixtures) {
        let Some(http) = &fixture.http else { continue };
        if http
            .handler
            .middleware
            .as_ref()
            .is_none_or(|middleware| middleware.cors.is_none())
        {
            continue;
        }
        checked += 1;
        let behaviour = catalogue.get(&fixture.id).and_then(|spec| spec.behaviour.as_ref());
        let Some(Behaviour::Fixed { status, headers, .. }) = behaviour else {
            panic!("{} does not use a fixed behaviour", fixture.id);
        };
        let is_cors = |name: &String| name.to_lowercase().starts_with("access-control-");
        assert!(
            !headers.keys().any(is_cors),
            "the handler of {} answers CORS itself",
            fixture.id
        );
        // The handler can only produce its own status, without CORS headers. ~keep
        let expected = &http.expected_response;
        assert!(
            expected.status_code != *status || expected.headers.keys().any(is_cors),
            "{} passes without its CORS block",
            fixture.id
        );
    }
    assert!(checked > 0, "the corpus has CORS fixtures");
}

#[test]
fn removing_the_cors_block_removes_the_configuration_only() {
    let mut fixture = sample_fixture(&json!({ "kind": "fixed" }));
    let payload = |fixture: &Value, language: &str| {
        let (groups, catalogue) = sample(fixture);
        let gaps = Gaps::load().expect("gap list");
        let plan = plan(language, &groups, &catalogue, &gaps).expect("every binding that serves drives CORS");
        plan.routes[0].payload.clone()
    };
    let without = fixture.clone();
    fixture["http"]["handler"]["middleware"] = json!({
        "cors": { "allowed_origins": ["https://example.com"], "allowed_methods": ["GET"], "allowed_headers": [] }
    });
    for language in serving_languages() {
        let mut configured = payload(&fixture, language);
        let bare = payload(&without, language);
        let cors = configured["middleware"]
            .as_object_mut()
            .and_then(|map| map.remove("cors"));
        assert!(cors.is_some(), "{language} loses the CORS block");
        assert_eq!(configured, bare, "{language}");
    }
}

#[test]
fn an_unknown_middleware_setting_stops_generation() {
    let dir = std::env::temp_dir().join(format!("spikard-e2e-http-middleware-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temporary directory");
    let mut fixture = sample_fixture(&json!({ "kind": "fixed" }));
    fixture["http"]["handler"]["middleware"] = json!({ "cors": { "allowed_origin": ["https://example.com"] } });
    std::fs::write(dir.join("invented.json"), json!([fixture]).to_string()).expect("fixture file");
    let groups = group_fixtures(&load_fixtures(&dir).expect("alef does not check the setting"));
    let config = E2eConfig {
        fixtures: dir.display().to_string(),
        ..e2e_config()
    };
    let results: Vec<_> = HARNESS_LANGUAGES
        .iter()
        .map(|language| (language, emit(language, &groups, &config).map(|files| files.len())))
        .collect();
    std::fs::remove_dir_all(&dir).expect("clean up");

    for (language, result) in results {
        let message = result.expect_err("the setting does not exist").to_string();
        assert!(
            message.contains("unknown setting `allowed_origin`"),
            "{language}: {message}"
        );
    }
}

#[test]
fn schema_and_code_agree_on_the_middleware() {
    let schema = schema();
    let blocks = schema
        .pointer("/$defs/middleware/properties")
        .and_then(Value::as_object)
        .expect("middleware definitions");
    let names: BTreeSet<&str> = blocks.keys().map(String::as_str).collect();
    let expected: BTreeSet<&str> = MIDDLEWARE.iter().map(|spec| spec.name).collect();
    assert_eq!(names, expected);
    for spec in MIDDLEWARE {
        let block = &blocks[spec.name];
        let block = block.get("items").unwrap_or(block);
        let settings: BTreeSet<&str> = block["properties"]
            .as_object()
            .expect("settings")
            .keys()
            .map(String::as_str)
            .collect();
        let expected: BTreeSet<&str> = spec.settings.iter().chain(spec.client_settings).copied().collect();
        assert_eq!(settings, expected, "{}", spec.name);
        assert_eq!(block["additionalProperties"], json!(false), "{}", spec.name);
        let required: Vec<&str> = block["required"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        assert_eq!(required, spec.required, "{}", spec.name);
    }
}

#[test]
fn python_leaves_out_parameters_its_app_cannot_declare() {
    let mut fixture = sample_fixture(&json!({ "kind": "echo", "from": "params" }));
    fixture["http"]["handler"]["parameters"] =
        json!({ "query": { "code": { "type": "string", "pattern": "^[a-z]+$" } } });
    let (groups, catalogue) = sample(&fixture);
    let gaps = Gaps::load().expect("gap list");
    let error = plan("python", &groups, &catalogue, &gaps).expect_err("no constraint API");
    assert!(
        matches!(
            error,
            HarnessError::UndeclaredGap {
                capability: Capability::ParamConstraints,
                ..
            }
        ),
        "{error}"
    );
    assert_eq!(
        plan("ruby", &groups, &catalogue, &gaps)
            .expect("ruby takes a schema")
            .routes
            .len(),
        1
    );
}

#[test]
fn java_and_kotlin_leave_out_schemas_their_builder_cannot_take() {
    let gaps = Gaps::load().expect("gap list");
    let bare = sample_fixture(&json!({ "kind": "fixed" }));
    let with = |key: &str, value: Value| {
        let mut fixture = bare.clone();
        fixture["http"]["handler"][key] = value;
        fixture
    };
    for (fixture, missing) in [
        (
            with("body_schema", json!({ "type": "object" })),
            Capability::RequestSchema,
        ),
        (
            with("parameters", json!({ "query": { "q": { "type": "string" } } })),
            Capability::ParamsSchema,
        ),
        (
            with("parameters", json!({ "files": { "image": { "required": true } } })),
            Capability::FileParams,
        ),
    ] {
        let (groups, catalogue) = sample(&fixture);
        for language in ["java", "kotlin"] {
            let error = plan(language, &groups, &catalogue, &gaps).expect_err("the builder needs a native pointer");
            assert!(
                matches!(&error, HarnessError::UndeclaredGap { capability, .. } if *capability == missing),
                "{language}: {error}"
            );
        }
        assert_eq!(
            plan("ruby", &groups, &catalogue, &gaps)
                .expect("ruby takes it")
                .routes
                .len(),
            1
        );
    }
    let (groups, catalogue) = sample(&bare);
    assert_eq!(
        plan("java", &groups, &catalogue, &gaps)
            .expect("nothing to marshal")
            .routes
            .len(),
        1
    );
}

#[test]
fn every_binding_with_a_harness_gets_a_plain_route() {
    let (groups, catalogue) = sample(&sample_fixture(&json!({ "kind": "fixed" })));
    let gaps = Gaps::load().expect("gap list");
    for language in HARNESS_LANGUAGES {
        let plan = plan(language, &groups, &catalogue, &gaps).expect("no gap");
        assert_eq!(plan.routes.len(), 1, "{language}");
        assert!(plan.undriven.is_empty(), "{language}");
    }
}

/// Every `owner::name` in PHP code. Either part is empty if it is not a plain identifier.
fn static_references(code: &str) -> Vec<(&str, &str)> {
    let outside = |c: char| !c.is_ascii_alphanumeric() && c != '_';
    code.match_indices("::")
        .map(|(at, separator)| {
            let owner = code[..at].rsplit(outside).next().unwrap_or_default();
            let name = code[at + separator.len()..].split(outside).next().unwrap_or_default();
            (owner, name)
        })
        .collect()
}

#[test]
fn php_static_methods_exist_in_the_extension_stub() {
    let stub = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../spikard-php/stubs/spikard_php_extension.php");
    let stub = std::fs::read_to_string(stub).expect("extension stub");
    let harness = emit("php", &groups(), &e2e_config())
        .expect("harness renders")
        .into_iter()
        .find(|file| file.path.ends_with("app_harness.php"))
        .expect("php emits its harness");
    let calls: Vec<_> = static_references(&harness.content)
        .into_iter()
        .filter(|(class, name)| !class.is_empty() && !name.is_empty())
        .collect();
    assert_eq!(
        calls.len(),
        7,
        "the server config and one call per middleware config object: {calls:?}"
    );
    for (class, name) in calls {
        let (_, declaration) = stub
            .split_once(&format!("final class {class}\n"))
            .unwrap_or_else(|| panic!("the extension has no class {class}"));
        let body = declaration.split("\n    }\n").next().unwrap_or_default();
        assert!(
            body.contains(&format!("public static function {name}(")),
            "the extension has no {class}::{name}"
        );
    }
}

#[test]
fn the_php_harness_serves_with_the_package_app() {
    let code = harness_code("php");
    assert!(code.contains("use Spikard\\App;\n"), "the package defines the app");
    assert!(
        code.contains("use Spikard\\Php\\RouteBuilder;\n"),
        "the extension defines the builder"
    );
    assert_eq!(code.matches("$app->registerRoute(").count(), 1);
}

#[test]
fn a_harness_exits_when_a_planned_route_is_not_registered() {
    for (language, exit) in [
        ("csharp", "throw new InvalidOperationException("),
        ("dart", "exit(1);"),
        ("elixir", "System.halt(1)"),
        ("go", "log.Fatalf(\"%d of %d routes are not registered\""),
        ("java", "System.exit(1);"),
        ("kotlin", "exitProcess(1)"),
        ("node", "process.exit(1);"),
        ("php", "exit(1);"),
        ("python", "sys.exit("),
        ("ruby", "abort("),
        ("swift", "exit(1)"),
    ] {
        let code = harness_code(language);
        let (_, after) = code
            .split_once("cannot register ")
            .unwrap_or_else(|| panic!("{language} reports a failed registration"));
        let exits = after
            .find(exit)
            .unwrap_or_else(|| panic!("{language} exits with `{exit}`"));
        // Java registers from a method below `main`, so the listening line follows the check. ~keep
        let listens = after
            .find("Harness listening on")
            .or_else(|| after.find("HARNESS_HOST="))
            .or_else(|| after.find("SUT_URL="))
            .or_else(|| after.find("\"SUT_URL\", $"))
            .unwrap_or_else(|| panic!("{language} announces its server"));
        assert!(exits < listens, "{language} serves before it checks its routes");
    }
}

#[test]
fn real_binding_specs_have_no_default_url() {
    let code = harness_code("ruby");
    assert!(code.contains("ENV.fetch('SUT_URL')\n"), "the specs read SUT_URL");
    for fallback in [
        "ENV.fetch('SUT_URL',",
        "MOCK_SERVER_URL",
        "http://localhost",
        "'http://127.0.0.1",
    ] {
        assert!(!code.contains(fallback), "the ruby specs fall back to `{fallback}`");
    }
}

#[test]
fn mock_server_suites_are_labelled_as_contract_suites() {
    let gaps = Gaps::load().expect("gap list");
    let config =
        std::fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../alef.toml")).expect("alef.toml");
    for language in ["dart", "kotlin_android", "wasm", "zig"] {
        assert!(gaps.is_contract_suite(language), "{language}");
        let name = gaps.suite_name(language);
        assert_eq!(name, format!("contract-{}", language.replace('_', "-")));
        let (_, table) = config
            .split_once(&format!("[crates.test.{language}]\n"))
            .expect("test table");
        let command = table
            .lines()
            .take_while(|line| !line.starts_with('['))
            .find(|line| line.starts_with("e2e = "))
            .expect("e2e command");
        assert!(
            command.contains(&format!("{name}:")),
            "{language} e2e does not announce {name}"
        );
    }
    for language in ["csharp", "kotlin", "php", "python"] {
        assert_eq!(gaps.suite_name(language), format!("e2e-{language}"));
    }
}
