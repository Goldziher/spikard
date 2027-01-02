//! Turns fixtures into the routes a harness registers.
//!
//! Every language's harness is rendered from the same [`HarnessRoute`] payload, which carries what the
//! framework must be configured with and what the handler does. The response a test expects is
//! deliberately not part of it. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use alef::E2eConfig;
use alef::e2e::fixture::{FixtureGroup, HttpExpectedResponse, HttpHandler, HttpMiddleware};
use serde_json::{Map, Value, json};

use crate::behaviour::{Behaviour, Catalogue, EchoSource};
use crate::capability::{Gaps, drives, required};
use crate::error::HarnessError;

/// Parameter groups of a fixture, with the `source` name the core's parameter validator uses.
const PARAMETER_SOURCES: [(&str, &str); 4] = [
    ("path", "path"),
    ("query", "query"),
    ("headers", "header"),
    ("cookies", "cookie"),
];

/// Fixture keys of a parameter that are not JSON Schema keywords.
const PARAMETER_META_KEYS: [&str; 4] = ["required", "optional", "annotation", "source"];

/// One route a harness registers.
#[derive(Debug, Clone, PartialEq)]
pub struct HarnessRoute {
    /// Fixture identifier.
    pub id: String,
    /// Everything the harness needs, as JSON.
    pub payload: Value,
}

/// The routes a language's harness registers, in fixture order.
///
/// # Errors
///
/// Returns an error if the fixtures cannot be read, if one has no behaviour, if one needs a capability
/// its binding lacks and `binding-gaps.json` does not record, or if one left out because of a recorded
/// gap would pass without its route.
pub fn routes(
    language: &str,
    groups: &[FixtureGroup],
    e2e_config: &E2eConfig,
) -> Result<Vec<HarnessRoute>, HarnessError> {
    let has_http = groups.iter().flat_map(|g| &g.fixtures).any(|f| f.http.is_some());
    if !has_http {
        return Ok(Vec::new());
    }
    let catalogue = Catalogue::load(Path::new(&e2e_config.fixtures))?;
    plan(language, groups, &catalogue, &Gaps::load()?).map(|plan| plan.routes)
}

/// The outcome of matching fixtures against a binding.
#[derive(Debug, Clone, Default)]
pub struct Plan {
    /// Routes the harness registers.
    pub routes: Vec<HarnessRoute>,
    /// Recorded gaps that at least one fixture ran into.
    pub gaps: BTreeSet<(String, String, crate::capability::Capability)>,
    /// Fixtures left out because of a recorded gap.
    pub undriven: BTreeSet<String>,
}

/// Match fixtures against what a binding can drive.
///
/// # Errors
///
/// See [`routes`].
pub fn plan(language: &str, groups: &[FixtureGroup], catalogue: &Catalogue, gaps: &Gaps) -> Result<Plan, HarnessError> {
    let mut plan = Plan::default();
    for fixture in groups.iter().flat_map(|group| &group.fixtures) {
        let Some(http) = &fixture.http else { continue };
        if fixture.skip.as_ref().is_some_and(|skip| skip.should_skip(language)) {
            continue;
        }
        let missing_behaviour = || HarnessError::MissingBehaviour {
            fixture: fixture.id.clone(),
        };
        let spec = catalogue.get(&fixture.id).ok_or_else(missing_behaviour)?;
        let behaviour = spec.behaviour.as_ref().ok_or_else(missing_behaviour)?;
        let params = params_schema(&http.handler.parameters);
        let echoes_params = matches!(
            behaviour,
            Behaviour::Echo {
                from: EchoSource::Params,
                ..
            }
        );
        if echoes_params && params.is_none() {
            return Err(HarnessError::EchoWithoutParameters {
                fixture: fixture.id.clone(),
            });
        }

        let category = fixture.resolved_category();
        let mut undriven = false;
        for capability in required(fixture, spec) {
            if drives(language, capability) {
                continue;
            }
            if !gaps.declares(language, &category, capability) {
                return Err(HarnessError::UndeclaredGap {
                    language: language.to_owned(),
                    category,
                    capability,
                    fixture: fixture.id.clone(),
                });
            }
            plan.gaps.insert((language.to_owned(), category.clone(), capability));
            undriven = true;
        }
        if undriven {
            if unknown_path_satisfies(&http.expected_response) {
                return Err(HarnessError::SatisfiedWithoutRoute {
                    language: language.to_owned(),
                    fixture: fixture.id.clone(),
                });
            }
            plan.undriven.insert(fixture.id.clone());
        } else {
            let mut payload = payload(&fixture.id, &http.handler, params, behaviour);
            crate::mutation::apply(fixture, &mut payload)?;
            plan.routes.push(HarnessRoute {
                id: fixture.id.clone(),
                payload,
            });
        }
    }
    Ok(plan)
}

const NOT_FOUND: u16 = 404;

/// The problem that a server answers on a path it has no route for.
fn unknown_path_problem() -> Value {
    json!({
        "type": "https://goldziher.github.io/spikard/errors/not-found",
        "title": "Resource Not Found",
        "status": NOT_FOUND,
        "detail": "No route matches the request",
        "code": "not_found",
    })
}

/// Whether the 404 that a server answers on a path it has no route for meets this expectation.
#[must_use]
pub fn unknown_path_satisfies(expected: &HttpExpectedResponse) -> bool {
    let problem = unknown_path_problem();
    let empty = |body: &Value| body.is_null() || body.as_str().is_some_and(str::is_empty);
    let is_part = |part: &Value| {
        part.as_object()
            .is_some_and(|part| part.iter().all(|(name, value)| problem.get(name) == Some(value)))
    };
    expected.status_code == NOT_FOUND
        && expected
            .body
            .as_ref()
            .is_none_or(|body| empty(body) || *body == problem)
        && expected
            .body_partial
            .as_ref()
            .is_none_or(|part| empty(part) || is_part(part))
        && expected.validation_errors.as_ref().is_none_or(Vec::is_empty)
        && expected.headers.values().all(|value| value == "<<absent>>")
}

/// Every route as one JSON array, which is what a harness embeds.
#[must_use]
pub fn routes_json(routes: &[HarnessRoute]) -> String {
    Value::Array(routes.iter().map(|route| route.payload.clone()).collect()).to_string()
}

fn payload(id: &str, handler: &HttpHandler, params: Option<Value>, behaviour: &Behaviour) -> Value {
    let mut map = Map::new();
    map.insert("id".to_owned(), json!(id));
    map.insert("method".to_owned(), json!(handler.method.to_uppercase()));
    map.insert("route".to_owned(), json!(handler.route));
    for (key, schema) in [
        ("request_schema_json", handler.body_schema.clone()),
        ("params_schema_json", params),
        (
            "file_params_json",
            handler.parameters.get("files").map(|files| json!(files)),
        ),
    ] {
        if let Some(schema) = schema {
            map.insert(key.to_owned(), json!(schema.to_string()));
        }
    }
    let middleware = handler.middleware.as_ref().map(middleware_payload).unwrap_or_default();
    map.insert("middleware".to_owned(), Value::Object(middleware));
    map.insert("behaviour".to_owned(), behaviour.payload());
    Value::Object(map)
}

/// Settings of a route that is built from an SDL document and its data.
const SDL_ROUTE_SETTINGS: [&str; 7] = [
    "enabled",
    "schema",
    "response_data",
    "introspection",
    "max_complexity",
    "max_depth",
    "field_errors",
];

/// Whether a fixture's `graphql` block is an SDL document with its data and limits.
#[must_use]
pub fn is_sdl_route(graphql: &Value) -> bool {
    graphql.get("schema").is_some_and(Value::is_string)
        && graphql
            .as_object()
            .is_some_and(|map| map.keys().all(|key| SDL_ROUTE_SETTINGS.contains(&key.as_str())))
}

/// Keys and formats of a parameter that a binding which derives schemas from handler types carries.
const TYPED_PARAMETER_KEYS: [&str; 7] = [
    "type",
    "enum",
    "default",
    "description",
    "required",
    "optional",
    "annotation",
];
const TYPED_PARAMETER_FORMATS: [&str; 5] = ["uuid", "date", "date-time", "time", "duration"];

/// Whether a parameter has a constraint beyond its type, such as `pattern` or `minLength`.
#[must_use]
pub fn has_parameter_constraints(parameters: &BTreeMap<String, BTreeMap<String, Value>>) -> bool {
    PARAMETER_SOURCES
        .iter()
        .filter_map(|(group, _)| parameters.get(*group))
        .flat_map(BTreeMap::values)
        .any(is_constrained)
}

fn is_constrained(schema: &Value) -> bool {
    schema
        .as_object()
        .into_iter()
        .flatten()
        .any(|(key, value)| match key.as_str() {
            "items" => is_constrained(value),
            "format" => value
                .as_str()
                .is_none_or(|format| !TYPED_PARAMETER_FORMATS.contains(&format)),
            key => !TYPED_PARAMETER_KEYS.contains(&key),
        })
}

/// The per-route middleware, in the spelling the core's config types deserialize.
///
/// Config objects travel as JSON text, scalars as themselves. Keys that only drive a test client
/// (`warmup_requests`) are dropped. ~keep
fn middleware_payload(middleware: &HttpMiddleware) -> Map<String, Value> {
    let mut map = Map::new();
    let mut config = |name: &str, value: Option<Value>| {
        if let Some(value) = value {
            map.insert(name.to_owned(), json!(value.to_string()));
        }
    };
    config(
        "cors",
        middleware.cors.as_ref().map(|cors| {
            let mut value = json!({
                "allowed_origins": cors.allow_origins,
                "allowed_methods": cors.allow_methods,
                "allowed_headers": cors.allow_headers,
            });
            if !cors.expose_headers.is_empty() {
                value["expose_headers"] = json!(cors.expose_headers);
            }
            if let Some(max_age) = cors.max_age {
                value["max_age"] = json!(max_age);
            }
            if cors.allow_credentials {
                value["allow_credentials"] = json!(true);
            }
            value
        }),
    );
    config("compression", middleware.compression.clone());
    config(
        "jwt_auth",
        middleware.jwt_auth.as_ref().map(|jwt| {
            with_defaults(
                jwt,
                &[
                    ("algorithm", json!("HS256")),
                    ("audience", json!([])),
                    ("leeway_secs", json!(0)),
                ],
            )
        }),
    );
    config(
        "api_key_auth",
        middleware
            .api_key_auth
            .as_ref()
            .map(|keys| with_defaults(keys, &[("keys", json!([])), ("header_name", json!("X-API-Key"))])),
    );
    config(
        "rate_limit",
        middleware.rate_limit.as_ref().map(|limit| {
            pick(
                limit,
                &[
                    "requests",
                    "period_ms",
                    "burst",
                    "key",
                    "max_keys",
                    "ipv6_prefix_length",
                ],
            )
        }),
    );
    config("authorization", middleware.authorization.as_ref().map(authorization));

    for (name, block, field) in [
        ("body_limit", &middleware.body_limit, "max_bytes"),
        ("request_timeout", &middleware.request_timeout, "seconds"),
        ("request_id", &middleware.request_id, "enabled"),
        ("websocket", &middleware.websocket, "enabled"),
    ] {
        if let Some(value) = block.as_ref().and_then(|block| block.get(field)) {
            map.insert(name.to_owned(), value.clone());
        }
    }
    map
}

fn pick(value: &Value, keys: &[&str]) -> Value {
    keys.iter()
        .filter_map(|key| value.get(key).map(|v| ((*key).to_owned(), v.clone())))
        .collect::<Map<_, _>>()
        .into()
}

/// Fill in the documented defaults of fields that the typed bindings require callers to pass. ~keep
fn with_defaults(value: &Value, defaults: &[(&str, Value)]) -> Value {
    let mut value = value.clone();
    if let Some(map) = value.as_object_mut() {
        for (key, default) in defaults {
            map.entry((*key).to_owned()).or_insert_with(|| default.clone());
        }
    }
    value
}

/// Spell out the singular `required_role` form, which typed bindings have no field for. ~keep
fn authorization(value: &Value) -> Value {
    let mut policy = pick(
        value,
        &[
            "required_roles",
            "required_scopes",
            "required_permissions",
            "require_all",
        ],
    );
    if let Some(role) = value.get("required_role") {
        policy["required_roles"] = json!([role]);
    }
    for key in ["required_roles", "required_scopes", "required_permissions"] {
        if policy.get(key).is_none() {
            policy[key] = json!([]);
        }
    }
    if policy.get("require_all").is_none() {
        policy["require_all"] = json!(true);
    }
    policy
}

/// The JSON Schema for a fixture's declared parameters, in the shape the core's `ParameterValidator` reads.
///
/// A parameter is required if it says so or is part of the path; otherwise it is required unless it says
/// it is optional or has a default. ~keep
#[must_use]
pub fn params_schema(parameters: &BTreeMap<String, BTreeMap<String, Value>>) -> Option<Value> {
    let mut properties = Map::new();
    let mut required = BTreeSet::new();
    for (group, source) in PARAMETER_SOURCES {
        for (name, declared) in parameters.get(group).into_iter().flatten() {
            let Some(declared) = declared.as_object() else {
                continue;
            };
            let mut schema: Map<String, Value> = declared
                .iter()
                .filter(|(key, _)| !PARAMETER_META_KEYS.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            schema.insert("source".to_owned(), json!(source));
            properties.insert(name.clone(), Value::Object(schema));
            if is_required(source, declared) {
                required.insert(name.clone());
            }
        }
    }
    (!properties.is_empty()).then(|| json!({ "type": "object", "properties": properties, "required": required }))
}

fn is_required(source: &str, declared: &Map<String, Value>) -> bool {
    let flag = |key: &str| declared.get(key).and_then(Value::as_bool);
    if flag("optional") == Some(true) || flag("required") == Some(false) {
        return false;
    }
    source == "path"
        || flag("required") == Some(true)
        || !(declared.contains_key("default") || declared.contains_key("optional"))
}
