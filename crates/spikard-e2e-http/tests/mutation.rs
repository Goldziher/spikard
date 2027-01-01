//! Checks on the harness variants of the mutation check: every category has a registration to remove,
//! a variant loses that registration and nothing else, and no pair is dropped without a reason. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use alef::{E2eConfig, Extension, FixtureGroup, GeneratedFile, ResolvedCrateConfig, group_fixtures, load_fixtures};
use serde_json::{Value, json};
use spikard_e2e_http::E2eHttpExtension;
use spikard_e2e_http::behaviour::Catalogue;
use spikard_e2e_http::capability::{Capability, Gaps, HARNESS_LANGUAGES, drives};
use spikard_e2e_http::error::HarnessError;
use spikard_e2e_http::harness::plan;
use spikard_e2e_http::mutation::{
    Pair, Registration, VariantRequest, matrix, registrations, replaying, variant, without_registration,
};

fn fixtures_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures")
}

fn groups() -> Vec<FixtureGroup> {
    group_fixtures(&load_fixtures(&fixtures_dir()).expect("fixtures load"))
}

fn catalogue() -> Catalogue {
    Catalogue::load(&fixtures_dir()).expect("every fixture uses the closed vocabulary")
}

fn gaps() -> Gaps {
    Gaps::load().expect("gap list")
}

fn e2e_config() -> E2eConfig {
    let mut config = E2eConfig {
        fixtures: fixtures_dir().display().to_string(),
        ..E2eConfig::default()
    };
    config.harness.imports = vec!["spikard".to_owned()];
    "content".clone_into(&mut config.harness.response_body_field);
    config
}

/// The languages whose generated suite talks to the binding's own server.
fn checked_languages() -> Vec<String> {
    let gaps = gaps();
    HARNESS_LANGUAGES
        .into_iter()
        .filter(|language| !gaps.is_contract_suite(language))
        .map(str::to_owned)
        .collect()
}

fn corpus_matrix(languages: &[String]) -> Vec<Pair> {
    matrix(languages, &groups(), &catalogue(), &gaps()).expect("the corpus has a matrix")
}

fn payloads(language: &str, groups: &[FixtureGroup]) -> BTreeMap<String, Value> {
    plan(language, groups, &catalogue(), &gaps())
        .expect("the corpus can be planned")
        .routes
        .into_iter()
        .map(|route| (route.id, route.payload))
        .collect()
}

fn render(language: &str, remove: Option<&str>, replay: Option<&str>) -> anyhow::Result<Vec<GeneratedFile>> {
    let request = VariantRequest { remove, replay };
    variant(
        language,
        request,
        &groups(),
        &e2e_config(),
        &ResolvedCrateConfig::default(),
    )
}

#[test]
fn every_category_with_requests_has_a_registration_to_remove() {
    let mut checked = 0;
    for group in groups() {
        if group.fixtures.iter().any(|fixture| fixture.http.is_some()) {
            checked += 1;
            let removed = registrations(&group.category).unwrap_or_default();
            assert!(!removed.is_empty(), "category `{}` has no entry", group.category);
        }
    }
    assert!(checked > 0, "the corpus sends requests");
}

#[test]
fn the_matrix_has_one_row_for_each_language_and_category() {
    let mut languages = checked_languages();
    languages.extend(["dart", "rust", "wasm"].map(str::to_owned));
    let pairs = corpus_matrix(&languages);
    let rows: BTreeSet<_> = pairs.iter().map(|pair| (&pair.language, &pair.category)).collect();
    assert_eq!(rows.len(), pairs.len(), "a pair is listed twice");
    assert_eq!(pairs.len(), languages.len() * groups().len());
    for pair in &pairs {
        assert_eq!(pair.not_applicable.is_some(), pair.fixtures.is_empty(), "{pair:?}");
        assert_eq!(pair.not_applicable.is_some(), pair.removes.is_empty(), "{pair:?}");
    }
}

#[test]
fn contract_suites_are_not_applicable() {
    let pairs = corpus_matrix(&["zig".to_owned()]);
    assert!(!pairs.is_empty());
    assert!(pairs.iter().all(|pair| {
        pair.not_applicable
            .as_ref()
            .is_some_and(|reason| reason.contains("contract suite"))
    }));
}

#[test]
fn a_category_the_binding_drives_is_checked() {
    let checked: BTreeSet<(String, String)> = corpus_matrix(&checked_languages())
        .into_iter()
        .filter(|pair| pair.not_applicable.is_none())
        .map(|pair| (pair.language, pair.category))
        .collect();
    for language in checked_languages() {
        for (category, capability) in [
            ("auth", Capability::JwtAuth),
            ("compression", Capability::Compression),
            ("cors", Capability::Cors),
            ("query_params", Capability::ParamsSchema),
            ("rate_limit", Capability::RateLimit),
            ("request_id", Capability::RequestId),
            ("request_timeout", Capability::RequestTimeout),
            ("url_encoded", Capability::RequestSchema),
        ] {
            assert_eq!(
                checked.contains(&(language.clone(), category.to_owned())),
                drives(&language, capability),
                "{language}/{category}"
            );
        }
        for category in ["response", "status_codes", "upload"] {
            assert!(
                checked.contains(&(language.clone(), category.to_owned())),
                "{language}/{category}"
            );
        }
    }
}

#[test]
fn a_binding_without_the_feature_is_not_applicable_and_says_why() {
    let pairs = corpus_matrix(&["python".to_owned()]);
    let hooks = pairs
        .iter()
        .find(|pair| pair.category == "lifecycle_hooks")
        .expect("lifecycle_hooks fixtures");
    assert_eq!(
        hooks.not_applicable.as_deref(),
        Some("the binding has no API for lifecycle_hooks")
    );
}

#[test]
fn a_variant_changes_the_routes_of_its_category_only() {
    let groups = groups();
    for language in checked_languages() {
        let generated = payloads(&language, &groups);
        for pair in corpus_matrix(std::slice::from_ref(&language)) {
            if pair.not_applicable.is_some() {
                continue;
            }
            let removed = without_registration(&groups, &pair.category).expect("the category exists");
            let mutated = payloads(&language, &removed);
            assert_eq!(
                generated.keys().collect::<Vec<_>>(),
                mutated.keys().collect::<Vec<_>>(),
                "{language}/{} keeps every route",
                pair.category
            );
            let changed: BTreeSet<String> = generated
                .iter()
                .filter(|(id, payload)| mutated[*id] != **payload)
                .map(|(id, _)| id.clone())
                .collect();
            assert_eq!(changed, pair.fixtures, "{language}/{}", pair.category);
        }
    }
}

#[test]
fn removing_a_middleware_leaves_the_rest_of_the_route() {
    let groups = groups();
    let generated = payloads("ruby", &groups);
    let mutated = payloads("ruby", &without_registration(&groups, "body_limits").expect("category"));
    let id = "body_over_limit_returns_413";
    let mut expected = generated[id].clone();
    let limit = expected["middleware"]
        .as_object_mut()
        .and_then(|middleware| middleware.remove("body_limit"));
    assert!(limit.is_some(), "the fixture configures a limit");
    assert_eq!(mutated[id], expected);
}

/// Where a route carries each capability that a variant can leave out. This is written out again, and not
/// read from `mutation.rs`, so that a wrong entry there fails. ~keep
const KEYS: [(Capability, &str); 13] = [
    (Capability::ApiKeyAuth, "/middleware/api_key_auth"),
    (Capability::Authorization, "/middleware/authorization"),
    (Capability::BodyLimit, "/middleware/body_limit"),
    (Capability::Compression, "/middleware/compression"),
    (Capability::Cors, "/middleware/cors"),
    (Capability::FileParams, "/file_params_json"),
    (Capability::JwtAuth, "/middleware/jwt_auth"),
    (Capability::ParamsSchema, "/params_schema_json"),
    (Capability::RateLimit, "/middleware/rate_limit"),
    (Capability::RequestId, "/middleware/request_id"),
    (Capability::RequestSchema, "/request_schema_json"),
    (Capability::RequestTimeout, "/middleware/request_timeout"),
    (Capability::Websocket, "/middleware/websocket"),
];

#[test]
fn a_variant_loses_each_feature_of_its_category() {
    let groups = groups();
    for language in checked_languages() {
        let generated = payloads(&language, &groups);
        let mut found = BTreeSet::new();
        for pair in corpus_matrix(std::slice::from_ref(&language)) {
            let features: Vec<Capability> = registrations(&pair.category)
                .unwrap_or_default()
                .iter()
                .filter_map(|registration| match registration {
                    Registration::Feature(capability) if drives(&language, *capability) => Some(*capability),
                    _ => None,
                })
                .collect();
            if features.is_empty() {
                continue;
            }
            let group = groups
                .iter()
                .find(|group| group.category == pair.category)
                .expect("the pair's category");
            let mutated = payloads(
                &language,
                &without_registration(&groups, &pair.category).expect("the category exists"),
            );
            let mut left = Vec::new();
            for capability in features {
                let (_, key) = KEYS
                    .iter()
                    .find(|(own, _)| *own == capability)
                    .unwrap_or_else(|| panic!("add {capability} to KEYS"));
                let carriers: Vec<&String> = group
                    .fixtures
                    .iter()
                    .map(|fixture| &fixture.id)
                    .filter(|id| generated.get(*id).is_some_and(|payload| payload.pointer(key).is_some()))
                    .collect();
                for id in &carriers {
                    assert_eq!(mutated[*id].pointer(key), None, "{language}: {id} keeps {capability}");
                }
                if !carriers.is_empty() {
                    left.push(capability.to_string());
                    found.insert(capability);
                }
            }
            assert_eq!(pair.removes, left, "{language}/{}", pair.category);
        }
        for (capability, key) in KEYS {
            // The routes of `body_limits` have a request schema too, and exist only with one. ~keep
            let reachable = capability != Capability::BodyLimit || drives(&language, Capability::RequestSchema);
            if drives(&language, capability) && reachable {
                assert!(found.contains(&capability), "{language}: no route has {key}");
            }
        }
    }
}

#[test]
fn a_feature_the_harness_cannot_register_is_not_listed_as_removed() {
    for (language, category, removes, not_driven) in [
        (
            "python",
            "server_config",
            vec!["jwt_auth", "api_key_auth", "rate_limit"],
            vec!["server_config"],
        ),
        ("python", "multipart", vec!["request_schema"], vec!["file_params"]),
        (
            "java",
            "problem_details",
            vec!["request_schema", "params_schema", "jwt_auth", "authorization"],
            vec![],
        ),
        ("ruby", "multipart", vec!["request_schema", "file_params"], vec![]),
        ("python", "lifecycle_hooks", vec![], vec![]),
    ] {
        let pair = corpus_matrix(&[language.to_owned()])
            .into_iter()
            .find(|pair| pair.category == category)
            .expect("the category has fixtures");
        assert_eq!(pair.removes, removes, "{language}/{category}");
        assert_eq!(pair.not_driven, not_driven, "{language}/{category}");
    }
}

#[test]
fn a_variant_harness_differs_and_its_tests_do_not() {
    for language in checked_languages() {
        let files = render(&language, Some("rate_limit"), None).expect("variant renders");
        let paths: Vec<String> = files.iter().map(|file| file.path.display().to_string()).collect();
        assert_eq!(files.len(), 1, "{language}: {paths:?}");
        assert!(
            ["harness", "Harness"].iter().any(|name| paths[0].contains(name)),
            "{language}: {} is a harness file",
            paths[0]
        );
    }
}

#[test]
fn generated_harnesses_are_not_variants() {
    let files = E2eHttpExtension::new()
        .emit_e2e(
            &groups(),
            &e2e_config(),
            &ResolvedCrateConfig::default(),
            "ruby",
            &[],
            &[],
        )
        .expect("harness renders");
    let changed = render("ruby", Some("cors"), None).expect("variant renders");
    let generated = files
        .iter()
        .find(|file| file.path == changed[0].path)
        .expect("same file");
    assert_ne!(generated.content, changed[0].content);
}

#[test]
fn a_variant_that_changes_nothing_is_an_error() {
    let error = render("python", None, None).expect_err("nothing was asked for");
    assert!(error.to_string().contains("does not differ"), "{error}");
    let error = render("python", Some("lifecycle_hooks"), None).expect_err("python has no hooks to remove");
    assert!(error.to_string().contains("does not differ"), "{error}");
}

#[test]
fn an_unknown_category_is_an_error() {
    let error = without_registration(&groups(), "teleport").expect_err("no such category");
    assert!(matches!(error, HarnessError::MissingMutation { .. }), "{error}");
}

fn sample(category: &str) -> (Vec<FixtureGroup>, Catalogue) {
    let fixture = json!({
        "id": "sample",
        "category": category,
        "description": "A sample",
        "behaviour": { "kind": "fixed" },
        "http": {
            "handler": { "route": "/", "method": "GET" },
            "request": { "method": "GET", "path": "/" },
            "expected_response": { "status_code": 200 }
        }
    });
    let mut catalogue = Catalogue::default();
    catalogue
        .add_file(&PathBuf::from("sample.json"), &json!([fixture]).to_string())
        .expect("sample behaviour");
    (
        group_fixtures(&[serde_json::from_value(fixture).expect("sample fixture")]),
        catalogue,
    )
}

#[test]
fn a_new_category_needs_an_entry() {
    let (groups, catalogue) = sample("invented");
    let error = matrix(&["go".to_owned()], &groups, &catalogue, &gaps()).expect_err("no entry");
    assert!(matches!(error, HarnessError::MissingMutation { .. }), "{error}");
}

#[test]
fn a_category_that_does_not_use_its_feature_is_an_error() {
    let (groups, catalogue) = sample("cors");
    let error = matrix(&["go".to_owned()], &groups, &catalogue, &gaps()).expect_err("no CORS block");
    assert!(matches!(error, HarnessError::NothingToRemove { .. }), "{error}");
}

#[test]
fn a_replaying_handler_survives_the_removal() {
    let groups = replaying(&groups(), "body_limits").expect("category");
    let mutated = payloads(
        "python",
        &without_registration(&groups, "body_limits").expect("category"),
    );
    let route = &mutated["body_over_limit_returns_413"];
    assert_eq!(route["middleware"], json!({}), "the limit is gone");
    assert_eq!(
        route["behaviour"]["status"], 413,
        "the handler answers what the test expects"
    );
    let control = &mutated["negative_control_body_limits"];
    assert_eq!(
        control["behaviour"]["headers"],
        json!({}),
        "a token is not a header value"
    );
}
