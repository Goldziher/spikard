//! What each binding's public API can drive, and the reviewed list of what it cannot.
//!
//! A fixture that needs something its binding has no API for is not given a stand-in. The gap must be
//! recorded in `binding-gaps.json`, and the fixture's route is then left out of the harness, so its test
//! gets the framework's 404 and fails until the API lands. A fixture that this 404 would satisfy stops
//! generation, and so does an unrecorded gap. ~keep

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use alef::e2e::fixture::Fixture;
use serde::Deserialize;

use crate::behaviour::{Behaviour, EchoSource, Feature, FixtureSpec};
use crate::error::HarnessError;

/// Languages this crate emits a harness for.
pub const HARNESS_LANGUAGES: [&str; 11] = [
    "csharp", "dart", "elixir", "go", "java", "kotlin", "node", "php", "python", "ruby", "swift",
];

const GAPS_JSON: &str = include_str!("../binding-gaps.json");

/// Something a harness needs the binding's public API for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
#[allow(missing_docs)]
pub enum Capability {
    ApiKeyAuth,
    Authorization,
    BackgroundTasks,
    BodyLimit,
    /// The handler can read the claims of the verified JSON Web Token.
    Claims,
    Compression,
    Cors,
    DependencyInjection,
    FileParams,
    /// A `graphql` block that configures more than an SDL document and its data.
    GraphqlConfig,
    /// A GraphQL route built from an SDL document and its data.
    GraphqlSdl,
    Grpc,
    /// A handler can fail with the language's own error mechanism.
    HandlerError,
    Jsonrpc,
    JwtAuth,
    LifecycleHooks,
    /// An uploaded file carries the headers of its multipart part.
    MultipartPartHeaders,
    Openapi,
    Openrpc,
    /// A parameter can carry a constraint beyond its type, such as `pattern`.
    ParamConstraints,
    ParamsSchema,
    RateLimit,
    /// The handler can read request data it did not declare.
    RawRequest,
    RequestId,
    RequestSchema,
    RequestTimeout,
    /// The binding can run a server for the routes registered on it.
    ServeHttp,
    ServerConfig,
    StaticFiles,
    Streaming,
    /// The handler can read the parameters after validation and coercion.
    ValidatedParams,
    Websocket,
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::ApiKeyAuth => "api_key_auth",
            Self::Authorization => "authorization",
            Self::BackgroundTasks => "background_tasks",
            Self::BodyLimit => "body_limit",
            Self::Claims => "claims",
            Self::Compression => "compression",
            Self::Cors => "cors",
            Self::DependencyInjection => "dependency_injection",
            Self::FileParams => "file_params",
            Self::GraphqlConfig => "graphql_config",
            Self::GraphqlSdl => "graphql_sdl",
            Self::Grpc => "grpc",
            Self::HandlerError => "handler_error",
            Self::Jsonrpc => "jsonrpc",
            Self::JwtAuth => "jwt_auth",
            Self::LifecycleHooks => "lifecycle_hooks",
            Self::MultipartPartHeaders => "multipart_part_headers",
            Self::Openapi => "openapi",
            Self::Openrpc => "openrpc",
            Self::ParamConstraints => "param_constraints",
            Self::ParamsSchema => "params_schema",
            Self::RateLimit => "rate_limit",
            Self::RawRequest => "raw_request",
            Self::RequestId => "request_id",
            Self::RequestSchema => "request_schema",
            Self::RequestTimeout => "request_timeout",
            Self::ServeHttp => "serve_http",
            Self::ServerConfig => "server_config",
            Self::StaticFiles => "static_files",
            Self::Streaming => "streaming",
            Self::ValidatedParams => "validated_params",
            Self::Websocket => "websocket",
        })
    }
}

impl From<Feature> for Capability {
    fn from(feature: Feature) -> Self {
        match feature {
            Feature::BackgroundTasks => Self::BackgroundTasks,
            Feature::DependencyInjection => Self::DependencyInjection,
            Feature::Graphql => Self::GraphqlConfig,
            Feature::Grpc => Self::Grpc,
            Feature::Jsonrpc => Self::Jsonrpc,
            Feature::LifecycleHooks => Self::LifecycleHooks,
            Feature::MultipartPartHeaders => Self::MultipartPartHeaders,
            Feature::Openapi => Self::Openapi,
            Feature::Openrpc => Self::Openrpc,
            Feature::ServerConfig => Self::ServerConfig,
            Feature::StaticFiles => Self::StaticFiles,
            Feature::Streaming => Self::Streaming,
            Feature::Websocket => Self::Websocket,
        }
    }
}

/// Whether the harness of `language` drives `capability` through the binding's public API.
///
/// Extend this together with the template that makes the call. ~keep
#[must_use]
pub fn drives(language: &str, capability: Capability) -> bool {
    match capability {
        Capability::ApiKeyAuth
        | Capability::Authorization
        | Capability::BodyLimit
        | Capability::Compression
        | Capability::Cors
        | Capability::JwtAuth
        | Capability::ParamConstraints
        | Capability::ParamsSchema
        | Capability::RateLimit
        | Capability::RequestId
        | Capability::RequestSchema
        | Capability::RequestTimeout
        | Capability::ServeHttp => true,
        Capability::FileParams => language != "python",
        // The public `App` of the Python binding derives everything from the handler's signature. ~keep
        Capability::RawRequest => language != "python",
        Capability::ValidatedParams => language != "elixir",
        Capability::Claims => !matches!(language, "elixir" | "kotlin" | "python"),
        Capability::HandlerError => language != "swift",
        Capability::BackgroundTasks
        | Capability::DependencyInjection
        | Capability::GraphqlConfig
        | Capability::GraphqlSdl
        | Capability::Grpc
        | Capability::Jsonrpc
        | Capability::LifecycleHooks
        | Capability::MultipartPartHeaders
        | Capability::Openapi
        | Capability::Openrpc
        | Capability::ServerConfig
        | Capability::StaticFiles
        | Capability::Streaming
        | Capability::Websocket => false,
    }
}

/// What a handler with this behaviour needs beyond a plain request and response.
const fn behaviour_needs(behaviour: &Behaviour) -> Option<Capability> {
    match behaviour {
        Behaviour::Echo {
            from: EchoSource::Params,
            ..
        } => Some(Capability::ValidatedParams),
        Behaviour::Echo {
            from: EchoSource::QueryParams | EchoSource::Headers | EchoSource::Cookies,
            ..
        } => Some(Capability::RawRequest),
        Behaviour::Echo {
            from: EchoSource::Claims,
            ..
        } => Some(Capability::Claims),
        Behaviour::Raise { .. } => Some(Capability::HandlerError),
        Behaviour::Stream { .. } => Some(Capability::Streaming),
        Behaviour::RecordHook { .. } => Some(Capability::LifecycleHooks),
        Behaviour::ReadDependency { .. } => Some(Capability::DependencyInjection),
        Behaviour::Echo { .. } | Behaviour::Fixed { .. } | Behaviour::Sleep { .. } => None,
    }
}

/// Everything a fixture needs from the binding.
#[must_use]
pub fn required(fixture: &Fixture, spec: &FixtureSpec) -> BTreeSet<Capability> {
    let mut needs: BTreeSet<Capability> = spec.features.iter().copied().map(Capability::from).collect();

    needs.extend(spec.behaviour.as_ref().and_then(behaviour_needs));

    let Some(http) = &fixture.http else {
        return needs;
    };
    needs.insert(Capability::ServeHttp);
    let handler = &http.handler;
    if handler.body_schema.is_some() {
        needs.insert(Capability::RequestSchema);
    }
    if crate::harness::params_schema(&handler.parameters).is_some() {
        needs.insert(Capability::ParamsSchema);
    }
    if crate::harness::has_parameter_constraints(&handler.parameters) {
        needs.insert(Capability::ParamConstraints);
    }
    if handler.parameters.contains_key("files") {
        needs.insert(Capability::FileParams);
    }
    let Some(middleware) = &handler.middleware else {
        return needs;
    };
    for (present, capability) in [
        (middleware.jwt_auth.is_some(), Capability::JwtAuth),
        (middleware.api_key_auth.is_some(), Capability::ApiKeyAuth),
        (middleware.compression.is_some(), Capability::Compression),
        (middleware.rate_limit.is_some(), Capability::RateLimit),
        (middleware.request_timeout.is_some(), Capability::RequestTimeout),
        (middleware.body_limit.is_some(), Capability::BodyLimit),
        (middleware.request_id.is_some(), Capability::RequestId),
        (middleware.cors.is_some(), Capability::Cors),
        (middleware.static_files.is_some(), Capability::StaticFiles),
        (middleware.lifecycle_hooks.is_some(), Capability::LifecycleHooks),
        (middleware.openrpc.is_some(), Capability::Openrpc),
        (middleware.background_tasks.is_some(), Capability::BackgroundTasks),
        (middleware.websocket.is_some(), Capability::Websocket),
        (middleware.authorization.is_some(), Capability::Authorization),
    ] {
        if present {
            needs.insert(capability);
        }
    }
    if let Some(graphql) = &middleware.graphql {
        needs.insert(if crate::harness::is_sdl_route(graphql) {
            Capability::GraphqlSdl
        } else {
            Capability::GraphqlConfig
        });
    }
    needs
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GapEntry {
    capability: Capability,
    categories: BTreeSet<String>,
    bindings: BTreeSet<String>,
    #[allow(dead_code)]
    reason: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GapFile {
    contract_suites: BTreeMap<String, String>,
    gaps: Vec<GapEntry>,
}

/// The reviewed list of what bindings cannot drive.
#[derive(Debug, Clone, Default)]
pub struct Gaps {
    contract_suites: BTreeSet<String>,
    declared: BTreeSet<(String, String, Capability)>,
}

impl Gaps {
    /// Load the list that ships with this crate.
    ///
    /// # Errors
    ///
    /// Returns an error if the list cannot be parsed or names a gap that is already closed.
    pub fn load() -> Result<Self, HarnessError> {
        Self::parse(GAPS_JSON)
    }

    /// Parse a gap list.
    ///
    /// # Errors
    ///
    /// See [`Gaps::load`].
    pub fn parse(text: &str) -> Result<Self, HarnessError> {
        let file: GapFile = serde_json::from_str(text).map_err(HarnessError::InvalidGaps)?;
        let mut declared = BTreeSet::new();
        for gap in file.gaps {
            for language in &gap.bindings {
                if !HARNESS_LANGUAGES.contains(&language.as_str()) {
                    return Err(HarnessError::UnknownLanguage(language.clone()));
                }
                if drives(language, gap.capability) {
                    return Err(HarnessError::StaleGap {
                        language: language.clone(),
                        capability: gap.capability,
                    });
                }
                for category in &gap.categories {
                    declared.insert((language.clone(), category.clone(), gap.capability));
                }
            }
        }
        Ok(Self {
            contract_suites: file.contract_suites.into_keys().collect(),
            declared,
        })
    }

    /// Whether the suite of `language` runs against alef's mock server instead of the binding.
    #[must_use]
    pub fn is_contract_suite(&self, language: &str) -> bool {
        self.contract_suites.contains(language)
    }

    /// The name a suite is reported under: `contract-<language>` or `e2e-<language>`.
    #[must_use]
    pub fn suite_name(&self, language: &str) -> String {
        let kind = if self.is_contract_suite(language) {
            "contract"
        } else {
            "e2e"
        };
        format!("{kind}-{}", language.replace('_', "-"))
    }

    /// Whether the gap is recorded.
    #[must_use]
    pub fn declares(&self, language: &str, category: &str, capability: Capability) -> bool {
        self.declared
            .contains(&(language.to_owned(), category.to_owned(), capability))
    }

    /// Every recorded `(language, category, capability)`.
    pub fn iter(&self) -> impl Iterator<Item = &(String, String, Capability)> {
        self.declared.iter()
    }
}
