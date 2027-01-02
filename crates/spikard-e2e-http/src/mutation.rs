//! Harness variants for the mutation check of ADR 0034.
//!
//! A suite counts as evidence only if it fails without the feature it names. For each fixture category
//! this module knows which registration the category is about, and emits the harness with exactly that
//! registration left out of the category's routes. The tests are the same; `scripts/ci/python/mutation_check.py`
//! runs them against the variant and requires a failure.
//!
//! A variant is requested by tagging the category's fixtures, because the fixtures are what every
//! language's emitter hands on to [`crate::harness::plan`]. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use alef::e2e::fixture::{Fixture, FixtureGroup, HttpExpectedResponse};
use alef::{E2eConfig, Extension, GeneratedFile, ResolvedCrateConfig};
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::E2eHttpExtension;
use crate::behaviour::{Behaviour, Catalogue};
use crate::capability::{Capability, Gaps, HARNESS_LANGUAGES, drives};
use crate::error::HarnessError;
use crate::harness::{HarnessRoute, plan};

const REMOVE_TAG: &str = "mutation-check:remove";
const REPLAY_TAG: &str = "mutation-check:replay";

const OK: u16 = 200;

/// Something a harness hands to the framework, without which the tests of a category must fail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Registration {
    /// Configuration that a route carries, or a feature registered on the app.
    Feature(Capability),
    /// The method a route is registered for.
    Method,
    /// The status and the headers that the handler gives its response.
    ResponseMetadata,
    /// The request body that the handler receives.
    HandlerBody,
}

impl fmt::Display for Registration {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Feature(capability) => fmt::Display::fmt(capability, f),
            Self::Method => f.write_str("method"),
            Self::ResponseMetadata => f.write_str("response_metadata"),
            Self::HandlerBody => f.write_str("handler_body"),
        }
    }
}

/// The registrations a category is about, or `None` for a category this module does not know.
#[must_use]
pub fn registrations(category: &str) -> Option<&'static [Registration]> {
    use Capability as C;
    use Registration::{Feature, HandlerBody, Method, ResponseMetadata};

    Some(match category {
        "auth" => &[Feature(C::JwtAuth), Feature(C::ApiKeyAuth), Feature(C::Authorization)],
        "background" | "background_tasks" => &[Feature(C::BackgroundTasks)],
        "body_limits" => &[Feature(C::BodyLimit)],
        "compression" => &[Feature(C::Compression)],
        "content_types" | "multipart" => &[Feature(C::RequestSchema), Feature(C::FileParams)],
        "cookies" | "edge_cases" | "headers" | "json_bodies" | "validation_errors" => {
            &[Feature(C::RequestSchema), Feature(C::ParamsSchema)]
        }
        "cors" => &[Feature(C::Cors)],
        "di" => &[Feature(C::DependencyInjection)],
        "graphql_operations" | "graphql_schema" => &[Feature(C::GraphqlSdl), Feature(C::GraphqlConfig)],
        "grpc" => &[Feature(C::Grpc)],
        "http_methods" => &[Method],
        "jsonrpc" => &[Feature(C::Jsonrpc)],
        "lifecycle_hooks" => &[Feature(C::LifecycleHooks)],
        "openapi" => &[Feature(C::Openapi)],
        "openrpc" => &[Feature(C::Openrpc)],
        "path_params" | "query_params" => &[Feature(C::ParamsSchema)],
        "problem_details" => &[
            Feature(C::RequestSchema),
            Feature(C::ParamsSchema),
            Feature(C::JwtAuth),
            Feature(C::Authorization),
        ],
        "rate_limit" => &[Feature(C::RateLimit)],
        "request_id" => &[Feature(C::RequestId)],
        "request_timeout" => &[Feature(C::RequestTimeout)],
        "response" | "status_codes" => &[ResponseMetadata],
        "health" | "response_validation" => &[Feature(C::ServerConfig)],
        "secure_defaults" => &[Feature(C::JwtAuth), Feature(C::ApiKeyAuth)],
        "server_config" => &[
            Feature(C::ServerConfig),
            Feature(C::JwtAuth),
            Feature(C::ApiKeyAuth),
            Feature(C::RateLimit),
        ],
        "sse" | "streaming" => &[Feature(C::Streaming)],
        "static_files" => &[Feature(C::StaticFiles)],
        "upload" => &[HandlerBody],
        "url_encoded" => &[Feature(C::RequestSchema)],
        "websocket" => &[Feature(C::Websocket)],
        _ => return None,
    })
}

/// Where a route's payload carries the configuration for a capability.
enum Location {
    /// A key of the route.
    Route(&'static str),
    /// A key of the route's `middleware` block.
    Middleware(&'static str),
}

/// `None` for a capability that no harness drives yet. Extend it together with [`drives`]. ~keep
const fn location(capability: Capability) -> Option<Location> {
    Some(match capability {
        Capability::ApiKeyAuth => Location::Middleware("api_key_auth"),
        Capability::Authorization => Location::Middleware("authorization"),
        Capability::BodyLimit => Location::Middleware("body_limit"),
        Capability::Compression => Location::Middleware("compression"),
        Capability::Cors => Location::Middleware("cors"),
        Capability::FileParams => Location::Route("file_params_json"),
        Capability::JwtAuth => Location::Middleware("jwt_auth"),
        Capability::ParamsSchema => Location::Route("params_schema_json"),
        Capability::RateLimit => Location::Middleware("rate_limit"),
        Capability::RequestId => Location::Middleware("request_id"),
        Capability::RequestSchema => Location::Route("request_schema_json"),
        Capability::RequestTimeout => Location::Middleware("request_timeout"),
        Capability::Websocket => Location::Middleware("websocket"),
        _ => return None,
    })
}

/// Refuse a registration that a harness makes but [`Registration::remove`] would leave in place.
///
/// Another registration of the category can still change its routes, so nothing else would notice. ~keep
fn check_locations(language: &str, category: &str, removed: &[Registration]) -> Result<(), HarnessError> {
    for registration in removed {
        if let Registration::Feature(capability) = *registration
            && drives(language, capability)
            && location(capability).is_none()
        {
            return Err(HarnessError::MissingLocation {
                language: language.to_owned(),
                category: category.to_owned(),
                capability,
            });
        }
    }
    Ok(())
}

impl Registration {
    /// Take this registration out of a route, and return whether the route had it.
    fn remove(self, payload: &mut Map<String, Value>) -> bool {
        let before = payload.clone();
        match self {
            Self::Feature(capability) => match location(capability) {
                Some(Location::Route(key)) => {
                    payload.remove(key);
                }
                Some(Location::Middleware(key)) => {
                    if let Some(middleware) = payload.get_mut("middleware").and_then(Value::as_object_mut) {
                        middleware.remove(key);
                    }
                }
                None => {}
            },
            Self::Method => {
                // The route stays, so that the framework answers for the method and not for the path. ~keep
                let other = if payload.get("method").is_some_and(|method| method == "POST") {
                    "PUT"
                } else {
                    "POST"
                };
                payload.insert("method".to_owned(), json!(other));
            }
            Self::ResponseMetadata => {
                let behaviour = payload.get_mut("behaviour").and_then(Value::as_object_mut);
                if let Some(behaviour) = behaviour.filter(|behaviour| behaviour.contains_key("status")) {
                    behaviour.insert("status".to_owned(), json!(OK));
                    behaviour.insert("headers".to_owned(), json!({}));
                }
            }
            Self::HandlerBody => {
                let reads_body = |behaviour: &Value| behaviour["kind"] == "echo" && behaviour["from"] == "body";
                if payload.get("behaviour").is_some_and(reads_body) {
                    let ignores_body = Behaviour::Fixed {
                        status: OK,
                        body: None,
                        headers: BTreeMap::new(),
                    };
                    payload.insert("behaviour".to_owned(), ignores_body.payload());
                }
            }
        }
        *payload != before
    }
}

/// Change a route as the tags of its fixture ask.
///
/// # Errors
///
/// Returns an error if the registration of the fixture's category is to be removed, and the category has
/// no entry in [`registrations`].
pub fn apply(fixture: &Fixture, payload: &mut Value) -> Result<(), HarnessError> {
    let tagged = |tag: &str| fixture.tags.iter().any(|own| own == tag);
    let Some(payload) = payload.as_object_mut() else {
        return Ok(());
    };
    if tagged(REPLAY_TAG)
        && let Some(http) = &fixture.http
    {
        payload.insert("behaviour".to_owned(), replay(&http.expected_response).payload());
    }
    if tagged(REMOVE_TAG) {
        let category = fixture.resolved_category();
        let removed = registrations(&category).ok_or(HarnessError::MissingMutation { category })?;
        for registration in removed {
            registration.remove(payload);
        }
    }
    Ok(())
}

/// The handler that ADR 0034 forbids: it answers with what the test expects.
///
/// It exists to show that the mutation check notices such a handler. ~keep
fn replay(expected: &HttpExpectedResponse) -> Behaviour {
    let is_token = |value: &str| value.starts_with("<<") && value.ends_with(">>");
    Behaviour::Fixed {
        status: expected.status_code,
        body: expected.body.clone().or_else(|| expected.body_partial.clone()),
        headers: expected
            .headers
            .iter()
            .filter(|(_, value)| !is_token(value))
            .map(|(name, value)| (name.clone(), value.clone()))
            .collect(),
    }
}

fn tag_category(groups: &[FixtureGroup], category: &str, tag: &str) -> Result<Vec<FixtureGroup>, HarnessError> {
    let mut groups = groups.to_vec();
    let mut found = false;
    for fixture in groups.iter_mut().flat_map(|group| &mut group.fixtures) {
        if fixture.resolved_category() == category {
            fixture.tags.push(tag.to_owned());
            found = true;
        }
    }
    if found {
        Ok(groups)
    } else {
        Err(HarnessError::MissingMutation {
            category: category.to_owned(),
        })
    }
}

/// The fixtures, marked so that the routes of `category` lose the registration the category is about.
///
/// # Errors
///
/// Returns an error if no fixture has this category.
pub fn without_registration(groups: &[FixtureGroup], category: &str) -> Result<Vec<FixtureGroup>, HarnessError> {
    tag_category(groups, category, REMOVE_TAG)
}

/// The fixtures, marked so that the handlers of `category` answer with the expected response.
///
/// # Errors
///
/// Returns an error if no fixture has this category.
pub fn replaying(groups: &[FixtureGroup], category: &str) -> Result<Vec<FixtureGroup>, HarnessError> {
    tag_category(groups, category, REPLAY_TAG)
}

/// One binding and one category, and what the mutation check does with them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pair {
    /// Binding language.
    pub language: String,
    /// Fixture category.
    pub category: String,
    /// The registrations that at least one route loses in the variant. Empty if the pair is not applicable.
    pub removes: Vec<String>,
    /// Registrations the category is also about, but that the harness cannot make, so the check says
    /// nothing about them. Empty if the pair is not applicable.
    pub not_driven: Vec<String>,
    /// Fixtures whose route differs in the variant.
    pub fixtures: BTreeSet<String>,
    /// Why there is nothing to remove, if that is so.
    pub not_applicable: Option<String>,
}

/// Every pair of a language and a category of the fixture tree.
///
/// # Errors
///
/// Returns an error if a language has neither a harness nor an entry under `contract_suites`, if a category
/// has no entry in [`registrations`], if the check does not know where a route carries a registration that
/// the harness makes, or if removing the registrations changes nothing and no recorded gap says why.
pub fn matrix(
    languages: &[String],
    groups: &[FixtureGroup],
    catalogue: &Catalogue,
    gaps: &Gaps,
) -> Result<Vec<Pair>, HarnessError> {
    let mut pairs = Vec::new();
    for language in languages {
        if gaps.is_contract_suite(language) {
            let reason = "contract suite: it does not run against the binding's server";
            pairs.extend(
                groups
                    .iter()
                    .map(|group| not_applicable(language, &group.category, reason)),
            );
            continue;
        }
        if !HARNESS_LANGUAGES.contains(&language.as_str()) {
            return Err(HarnessError::UnknownLanguage(language.clone()));
        }
        let routes = plan(language, groups, catalogue, gaps)?.routes;
        for group in groups {
            pairs.push(pair(language, group, &routes, gaps)?);
        }
    }
    Ok(pairs)
}

fn not_applicable(language: &str, category: &str, reason: impl Into<String>) -> Pair {
    Pair {
        language: language.to_owned(),
        category: category.to_owned(),
        removes: Vec::new(),
        not_driven: Vec::new(),
        fixtures: BTreeSet::new(),
        not_applicable: Some(reason.into()),
    }
}

fn pair(language: &str, group: &FixtureGroup, routes: &[HarnessRoute], gaps: &Gaps) -> Result<Pair, HarnessError> {
    let category = &group.category;
    let served: Vec<&Fixture> = group.fixtures.iter().filter(|f| f.http.is_some()).collect();
    if served.is_empty() {
        return Ok(not_applicable(language, category, "no fixture sends an HTTP request"));
    }
    let skipped = |fixture: &&Fixture| fixture.skip.as_ref().is_some_and(|skip| skip.should_skip(language));
    if served.iter().all(skipped) {
        let reason = "every fixture that sends an HTTP request is skipped for this binding";
        return Ok(not_applicable(language, category, reason));
    }

    let missing = || HarnessError::MissingMutation {
        category: category.clone(),
    };
    let removed = registrations(category).ok_or_else(missing)?;
    check_locations(language, category, removed)?;
    let not_driven: Vec<String> = removed
        .iter()
        .filter(|registration| match registration {
            Registration::Feature(capability) => {
                !drives(language, *capability) && gaps.declares(language, category, *capability)
            }
            _ => false,
        })
        .map(ToString::to_string)
        .collect();

    let ids: BTreeSet<&str> = served.iter().map(|fixture| fixture.id.as_str()).collect();
    let own: Vec<&HarnessRoute> = routes.iter().filter(|route| ids.contains(route.id.as_str())).collect();
    let mut removes = Vec::new();
    let mut fixtures = BTreeSet::new();
    for registration in removed {
        let changed: Vec<String> = own
            .iter()
            .filter(|route| {
                let mut payload = route.payload.as_object().cloned().unwrap_or_default();
                registration.remove(&mut payload)
            })
            .map(|route| route.id.clone())
            .collect();
        if !changed.is_empty() {
            removes.push(registration.to_string());
            fixtures.extend(changed);
        }
    }
    if !fixtures.is_empty() {
        return Ok(Pair {
            language: language.to_owned(),
            category: category.clone(),
            removes,
            not_driven,
            fixtures,
            not_applicable: None,
        });
    }

    let recorded: Vec<String> = gaps
        .iter()
        .filter(|(gap_language, gap_category, _)| gap_language == language && gap_category == category)
        .map(|(_, _, capability)| capability.to_string())
        .collect();
    if recorded.is_empty() || (!own.is_empty() && not_driven.is_empty()) {
        return Err(HarnessError::NothingToRemove {
            language: language.to_owned(),
            category: category.clone(),
        });
    }
    let reason = format!("the binding has no API for {}", recorded.join(", "));
    Ok(not_applicable(language, category, reason))
}

/// Which harness [`variant`] renders. With neither field set it is the generated one.
#[derive(Debug, Clone, Copy, Default)]
pub struct VariantRequest<'a> {
    /// Category to remove the registration of.
    pub remove: Option<&'a str>,
    /// Category whose handlers answer with the expected response.
    pub replay: Option<&'a str>,
}

/// Render the files in which the requested harness differs from the generated one.
///
/// # Errors
///
/// Returns an error if a category does not exist, if a harness cannot be generated, or if the variant is
/// the same as the generated harness.
pub fn variant(
    language: &str,
    request: VariantRequest<'_>,
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
    config: &ResolvedCrateConfig,
) -> anyhow::Result<Vec<GeneratedFile>> {
    let emit =
        |groups: &[FixtureGroup]| E2eHttpExtension::new().emit_e2e(groups, e2e_config, config, language, &[], &[]);
    let mut changed = groups.to_vec();
    if let Some(category) = request.replay {
        changed = replaying(&changed, category)?;
    }
    if let Some(category) = request.remove {
        changed = without_registration(&changed, category)?;
    }
    let generated: BTreeMap<_, _> = emit(groups)?
        .into_iter()
        .map(|file| (file.path, file.content))
        .collect();
    let files: Vec<GeneratedFile> = emit(&changed)?
        .into_iter()
        .filter(|file| generated.get(&file.path) != Some(&file.content))
        .collect();
    if files.is_empty() {
        return Err(HarnessError::UnchangedVariant(language.to_owned()).into());
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_registration_that_a_harness_makes_needs_a_location() {
        // No category is about this capability, but every harness except Swift's drives it. ~keep
        let without_location = Capability::HandlerError;
        assert!(drives("python", without_location) && location(without_location).is_none());
        let removed = [
            Registration::Feature(Capability::JwtAuth),
            Registration::Feature(without_location),
        ];
        let error = check_locations("python", "server_config", &removed).expect_err("it would stay in the variant");
        assert!(
            matches!(error, HarnessError::MissingLocation { capability, .. } if capability == without_location),
            "{error}"
        );
        assert!(
            check_locations("swift", "server_config", &removed).is_ok(),
            "not driven"
        );
    }

    #[test]
    fn removing_says_whether_the_route_had_the_registration() {
        let route = json!({
            "method": "GET",
            "middleware": { "jwt_auth": "{}" },
            "behaviour": { "kind": "fixed", "status": 200, "headers": {} },
        });
        for (registration, had) in [
            (Registration::Feature(Capability::JwtAuth), true),
            (Registration::Feature(Capability::ApiKeyAuth), false),
            (Registration::Feature(Capability::RequestSchema), false),
            (Registration::Feature(Capability::ServerConfig), false),
            (Registration::Method, true),
            (Registration::ResponseMetadata, false),
            (Registration::HandlerBody, false),
        ] {
            let mut payload = route.as_object().cloned().unwrap_or_default();
            assert_eq!(registration.remove(&mut payload), had, "{registration}");
        }
    }
}
