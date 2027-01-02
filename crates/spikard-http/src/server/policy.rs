//! The settings in effect for each route.
//!
//! The pipeline has one stack of layers for the whole server. A layer reads its setting from the [`RoutePolicy`] of
//! the matched route, so a setting of a route replaces the one of the server and never adds to it.

use super::layers::compression;
use super::route_table::{RouteFamily, RouteTable};
use crate::auth::ApiKeyVerifier;
use crate::auth::jwt::JwtVerifier;
use crate::config::ServerLimits;
use crate::error::{BuildError, ConfigError};
use crate::rate_limiter::RateLimiter;
use crate::{
    AuthorizationConfig, CompressionConfig, CorsConfig, LifecycleHookPhase, LifecycleHookRef, LifecycleHooks,
    LifecycleHooksConfig, ResponseValidationMode, Route, ServerConfig,
};
use axum::http::header::ACCESS_CONTROL_REQUEST_METHOD;
use axum::http::{HeaderMap, Method};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// The settings of one route, after the settings of the server have filled the gaps.
pub struct RoutePolicy {
    pub(crate) family: RouteFamily,
    /// Whether `ServerConfig::public_routes` lists the route. `jwt` and `api_key` already take it into account: the
    /// route does not get the ones of the server, except for the `jwt` that its own `authorization` reads the claims of.
    pub(crate) public: bool,
    pub(crate) cors: Option<Arc<CorsConfig>>,
    pub(crate) request_id: bool,
    /// The time until the response headers
    pub(crate) timeout: Option<Duration>,
    /// The time that a stream may stay silent
    pub(crate) stream_idle_timeout: Option<Duration>,
    pub(crate) body_limit: Option<usize>,
    /// The limiter of the route, or the one that every route without its own shares
    pub(crate) rate_limit: Option<Arc<RateLimiter>>,
    pub(crate) jwt: Option<Arc<JwtVerifier>>,
    pub(crate) api_key: Option<Arc<ApiKeyVerifier>>,
    pub(crate) authorization: Option<Arc<AuthorizationConfig>>,
    pub(crate) compression: Option<Arc<CompressionConfig>>,
    pub(crate) hooks: Arc<LifecycleHooks>,
    /// What step 13 does with a response that does not match its schema
    pub(crate) response_validation: ResponseValidationMode,
    /// Whether the client receives the cause of a failure of the server
    pub(crate) expose_error_details: bool,
}

/// An entry of `ServerConfig::public_routes`.
struct PublicPattern {
    pattern: String,
    matched: bool,
}

impl PublicPattern {
    /// Whether the pattern is `path`, or a prefix of it that ends with `/*`.
    fn matches(&self, path: &str) -> bool {
        self.pattern == path
            || self
                .pattern
                .strip_suffix('*')
                .filter(|prefix| prefix.ends_with('/'))
                .is_some_and(|prefix| path.starts_with(prefix))
    }
}

/// Resolves the policy of each route while the route table is filled.
///
/// The verifiers and the limiter of the server are built here, once.
pub struct PolicyResolver {
    request_id: bool,
    limits: ServerLimits,
    rate_limit: Option<Arc<RateLimiter>>,
    jwt: Option<Arc<JwtVerifier>>,
    api_key: Option<Arc<ApiKeyVerifier>>,
    compression: Option<Arc<CompressionConfig>>,
    hooks: Arc<LifecycleHooks>,
    response_validation: ResponseValidationMode,
    expose_error_details: bool,
    public_routes: Vec<PublicPattern>,
}

impl PolicyResolver {
    /// Read the settings of the server.
    ///
    /// # Errors
    ///
    /// Returns the setting that the server cannot use.
    pub(crate) fn new(config: &ServerConfig) -> Result<Self, ConfigError> {
        let rate_limit = config
            .rate_limit
            .as_ref()
            .map(|config| RateLimiter::from_config("rate_limit", config))
            .transpose()?;
        let jwt = config
            .jwt_auth
            .as_ref()
            .map(|config| JwtVerifier::from_config("server.jwt_auth", config))
            .transpose()?;
        let api_key = config
            .api_key_auth
            .as_ref()
            .map(|config| ApiKeyVerifier::new("server.api_key_auth", config))
            .transpose()?;

        Ok(Self {
            request_id: config.enable_request_id,
            limits: config.limits(),
            rate_limit: rate_limit.map(Arc::new),
            jwt: jwt.map(Arc::new),
            api_key: api_key.map(Arc::new),
            compression: config.compression.clone().map(Arc::new),
            hooks: config.lifecycle_hooks.clone().unwrap_or_default(),
            response_validation: config.response_validation,
            expose_error_details: config.expose_error_details,
            public_routes: config
                .public_routes
                .iter()
                .map(|pattern| PublicPattern {
                    pattern: pattern.clone(),
                    matched: false,
                })
                .collect(),
        })
    }

    /// The policy of a request that no route in the table matches: the settings of the server, credentials required.
    pub(crate) fn default_policy(&self) -> Arc<RoutePolicy> {
        Arc::new(self.server_policy(RouteFamily::Fallback, false))
    }

    /// The policy of a route that the server registers itself, such as a documentation page. A health endpoint is
    /// always public, because an orchestrator has no credentials.
    pub(crate) fn resolve_service(&mut self, family: RouteFamily, template: &str) -> Arc<RoutePolicy> {
        let public = self.is_public(&[template]) || family == RouteFamily::Health;
        Arc::new(self.server_policy(family, public))
    }

    /// The policy of a route of the application. `template` is the path of the route as axum matches it.
    ///
    /// # Errors
    ///
    /// Returns the setting of the route that the server cannot use, or the hook that is not registered.
    pub(crate) fn resolve(
        &mut self,
        family: RouteFamily,
        template: &str,
        route: &Route,
    ) -> Result<Arc<RoutePolicy>, BuildError> {
        let label = format!("{} {}", route.method.as_str(), route.path);
        let field = |setting: &str| format!("routes[{label}].{setting}");
        let public = self.is_public(&[&route.path, template]);
        let mut policy = self.server_policy(family, public);

        policy.cors = route.cors.clone().map(Arc::new);
        policy.authorization = route.authorization.clone().map(Arc::new);
        policy.hooks = resolve_hooks(&label, &self.hooks, route.lifecycle_hooks.as_ref())?;
        if let Some(request_id) = route.request_id {
            policy.request_id = request_id.enabled;
        }
        if let Some(seconds) = route.request_timeout_secs {
            policy.timeout = Some(Duration::from_secs(seconds)).filter(|timeout| !timeout.is_zero());
        }
        if let Some(millis) = route.stream_idle_timeout_ms {
            policy.stream_idle_timeout = Some(Duration::from_millis(millis)).filter(|timeout| !timeout.is_zero());
        }
        if let Some(bytes) = route.body_limit {
            policy.body_limit = Some(bytes).filter(|bytes| *bytes != 0);
        }
        if let Some(config) = &route.rate_limit {
            policy.rate_limit = Some(Arc::new(RateLimiter::from_config(&field("rate_limit"), config)?));
        }
        if policy.authorization.is_some() {
            // ~keep A public route loses the token check of the server, and without claims nothing would be authorized.
            policy.jwt.clone_from(&self.jwt);
        }
        if let Some(config) = &route.jwt_auth {
            policy.jwt = Some(Arc::new(JwtVerifier::from_config(&field("jwt_auth"), config)?));
        }
        if let Some(config) = &route.api_key_auth {
            policy.api_key = Some(Arc::new(ApiKeyVerifier::new(&field("api_key_auth"), config)?));
        }
        if let Some(config) = &route.compression {
            compression::check(&field("compression"), config)?;
            policy.compression = Some(Arc::new(config.clone()));
        }
        Ok(Arc::new(policy))
    }

    /// Check that every entry of `ServerConfig::public_routes` matched a route. Call it after the last route.
    ///
    /// # Errors
    ///
    /// Returns [`BuildError::UnknownPublicRoute`] with the first entry that matched none.
    pub(crate) fn check_public_routes(&self) -> Result<(), BuildError> {
        self.public_routes
            .iter()
            .find(|pattern| !pattern.matched)
            .map_or(Ok(()), |unknown| {
                Err(BuildError::UnknownPublicRoute {
                    pattern: unknown.pattern.clone(),
                })
            })
    }

    fn is_public(&mut self, paths: &[&str]) -> bool {
        let mut public = false;
        for pattern in &mut self.public_routes {
            if paths.iter().any(|path| pattern.matches(path)) {
                pattern.matched = true;
                public = true;
            }
        }
        public
    }

    /// The settings of the server alone. A public route does not get its credentials.
    fn server_policy(&self, family: RouteFamily, public: bool) -> RoutePolicy {
        RoutePolicy {
            family,
            public,
            cors: None,
            request_id: self.request_id,
            timeout: self.limits.response_headers_timeout,
            stream_idle_timeout: self.limits.stream_idle_timeout,
            body_limit: self.limits.max_body_size,
            rate_limit: self.rate_limit.clone(),
            jwt: self.jwt.clone().filter(|_| !public),
            api_key: self.api_key.clone().filter(|_| !public),
            authorization: None,
            compression: self.compression.clone(),
            hooks: Arc::clone(&self.hooks),
            response_validation: self.response_validation,
            expose_error_details: self.expose_error_details,
        }
    }
}

/// The hooks of a route: those of the server, in the order of registration.
///
/// A route can name hooks. Each name has to be a hook of the server for the same phase, which runs on the route in any
/// case and runs once.
///
/// # Errors
///
/// Returns [`BuildError::UnknownHook`] for a name that is not registered for its phase.
pub fn resolve_hooks(
    route: &str,
    server: &Arc<LifecycleHooks>,
    selection: Option<&LifecycleHooksConfig>,
) -> Result<Arc<LifecycleHooks>, BuildError> {
    if let Some(selection) = selection {
        check_names(route, LifecycleHookPhase::OnRequest, &selection.on_request, |name| {
            server.on_request_hooks().iter().any(|hook| hook.name() == name)
        })?;
        check_names(
            route,
            LifecycleHookPhase::PreValidation,
            &selection.pre_validation,
            |name| server.pre_validation_hooks().iter().any(|hook| hook.name() == name),
        )?;
        check_names(route, LifecycleHookPhase::PreHandler, &selection.pre_handler, |name| {
            server.pre_handler_hooks().iter().any(|hook| hook.name() == name)
        })?;
        check_names(route, LifecycleHookPhase::OnResponse, &selection.on_response, |name| {
            server.on_response_hooks().iter().any(|hook| hook.name() == name)
        })?;
        check_names(route, LifecycleHookPhase::OnError, &selection.on_error, |name| {
            server.on_error_hooks().iter().any(|hook| hook.name() == name)
        })?;
    }
    Ok(Arc::clone(server))
}

fn check_names(
    route: &str,
    phase: LifecycleHookPhase,
    references: &[LifecycleHookRef],
    is_registered: impl Fn(&str) -> bool,
) -> Result<(), BuildError> {
    references
        .iter()
        .find(|reference| !is_registered(&reference.name))
        .map_or(Ok(()), |unknown| {
            Err(BuildError::UnknownHook {
                route: route.to_string(),
                phase,
                name: unknown.name.clone(),
            })
        })
}

struct MethodPolicy {
    /// `None` is every method
    method: Option<Method>,
    policy: Arc<RoutePolicy>,
}

/// The policies by the path that axum matched, and the policy of every other request.
pub struct PolicyTable {
    by_route: HashMap<Arc<str>, Vec<MethodPolicy>>,
    default: Arc<RoutePolicy>,
}

impl PolicyTable {
    /// Index the policies of a complete route table. `default` is [`PolicyResolver::default_policy`].
    pub(crate) fn new(routes: &RouteTable, default: Arc<RoutePolicy>) -> Self {
        let mut by_route: HashMap<Arc<str>, Vec<MethodPolicy>> = HashMap::new();
        for entry in routes.iter() {
            by_route
                .entry(Arc::clone(&entry.template))
                .or_default()
                .push(MethodPolicy {
                    method: entry.method.clone(),
                    policy: Arc::clone(&entry.policy),
                });
        }
        Self { by_route, default }
    }

    /// The policy of a request. `matched_path` is the value of axum's `MatchedPath`.
    ///
    /// `HEAD` has the policy of `GET` unless it has a route of its own. An `OPTIONS` request without a route of its
    /// own is a preflight: it has the policy of the method it asks for, or else of any route of the path, if that one
    /// has a CORS configuration. Every other request without an entry gets the default policy, so an unknown path or
    /// method and an attached router fail closed.
    pub(crate) fn for_request(
        &self,
        matched_path: Option<&str>,
        method: &Method,
        headers: &HeaderMap,
    ) -> &Arc<RoutePolicy> {
        let Some(policies) = matched_path.and_then(|path| self.by_route.get(path)) else {
            return &self.default;
        };
        let find = |method: &Method| {
            policies
                .iter()
                .find(|entry| entry.method.as_ref().is_none_or(|own| own == method))
                .map(|entry| &entry.policy)
        };

        let found = find(method).or_else(|| match *method {
            Method::HEAD => find(&Method::GET),
            Method::OPTIONS => headers
                .get(ACCESS_CONTROL_REQUEST_METHOD)
                .and_then(|requested| Method::from_bytes(requested.as_bytes()).ok())
                .and_then(|requested| find(&requested))
                .into_iter()
                .chain(policies.iter().map(|entry| &entry.policy))
                .find(|policy| policy.cors.is_some()),
            _ => None,
        });
        found.unwrap_or(&self.default)
    }

    /// The policy of a request that no route in the table matches.
    pub(crate) const fn default_policy(&self) -> &Arc<RoutePolicy> {
        &self.default
    }
}

#[cfg(test)]
mod tests {
    use super::super::route_table::{Endpoint, NewRoute};
    use super::*;
    use crate::lifecycle::{HookOutcome, request_hook};
    use crate::{ApiKeyConfig, JwtConfig, RateLimitConfig, RequestIdConfig};
    use axum::http::HeaderValue;
    use axum::routing::MethodRouter;

    fn protected() -> ServerConfig {
        ServerConfig {
            api_key_auth: Some(ApiKeyConfig::from_keys(["server-key"])),
            ..ServerConfig::default()
        }
    }

    fn resolver(config: &ServerConfig) -> PolicyResolver {
        PolicyResolver::new(config).expect("a valid configuration")
    }

    fn route(path: &str) -> Route {
        Route {
            path: path.to_string(),
            ..Route::default()
        }
    }

    fn resolve(resolver: &mut PolicyResolver, route: &Route) -> Arc<RoutePolicy> {
        let template = super::super::route_table::template_of(&route.path);
        resolver
            .resolve(RouteFamily::User, &template, route)
            .unwrap_or_else(|error| panic!("{error}"))
    }

    fn cors() -> CorsConfig {
        CorsConfig {
            allowed_origins: vec!["https://app.example.com".to_string()],
            allowed_methods: vec!["GET".to_string()],
            ..CorsConfig::default()
        }
    }

    fn table(routes: Vec<(Option<Method>, &str, Arc<RoutePolicy>)>, default: Arc<RoutePolicy>) -> PolicyTable {
        let mut table = RouteTable::default();
        for (method, template, policy) in routes {
            table
                .insert(NewRoute {
                    family: RouteFamily::Documentation,
                    method,
                    template: template.to_string(),
                    endpoint: Endpoint::Service(MethodRouter::new()),
                    policy,
                })
                .expect("a new route");
        }
        PolicyTable::new(&table, default)
    }

    #[test]
    fn a_route_without_settings_has_those_of_the_server() {
        let config = ServerConfig {
            enable_request_id: true,
            response_headers_timeout_ms: Some(7_000),
            stream_idle_timeout_ms: Some(9_000),
            response_validation: ResponseValidationMode::Log,
            expose_error_details: true,
            max_body_size: Some(100),
            rate_limit: Some(RateLimitConfig::default()),
            ..protected()
        };
        let mut resolver = resolver(&config);

        let first = resolve(&mut resolver, &route("/first"));
        let second = resolve(&mut resolver, &route("/second"));

        assert!(first.request_id);
        assert_eq!(first.timeout, Some(Duration::from_secs(7)));
        assert_eq!(first.stream_idle_timeout, Some(Duration::from_secs(9)));
        assert_eq!(first.response_validation, ResponseValidationMode::Log);
        assert!(first.expose_error_details);
        assert_eq!(first.body_limit, Some(100));
        assert!(first.api_key.is_some());
        let (Some(first), Some(second)) = (&first.rate_limit, &second.rate_limit) else {
            panic!("both routes have the limiter of the server");
        };
        assert!(Arc::ptr_eq(first, second));
    }

    #[test]
    fn the_credential_verifiers_are_built_once_and_shared() {
        let config = ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret("a-test-secret-that-has-32-bytes!")),
            ..protected()
        };
        let mut resolver = resolver(&config);

        let first = resolve(&mut resolver, &route("/first"));
        let second = resolve(&mut resolver, &route("/second"));

        let (Some(first_jwt), Some(second_jwt)) = (&first.jwt, &second.jwt) else {
            panic!("both routes have the token check of the server");
        };
        assert!(Arc::ptr_eq(first_jwt, second_jwt));
        let (Some(first_key), Some(second_key)) = (&first.api_key, &second.api_key) else {
            panic!("both routes have the key check of the server");
        };
        assert!(Arc::ptr_eq(first_key, second_key));
    }

    #[test]
    fn a_limit_of_0_on_a_route_turns_the_one_of_the_server_off() {
        let mut resolver = resolver(&ServerConfig::default());
        let unlimited = Route {
            body_limit: Some(0),
            request_timeout_secs: Some(0),
            stream_idle_timeout_ms: Some(0),
            ..route("/unlimited")
        };

        let policy = resolve(&mut resolver, &unlimited);

        assert_eq!(policy.body_limit, None);
        assert_eq!(policy.timeout, None);
        assert_eq!(policy.stream_idle_timeout, None);
        assert_eq!(resolver.default_policy().body_limit, Some(1_048_576));
    }

    #[test]
    fn a_setting_of_a_route_replaces_the_one_of_the_server() {
        let config = ServerConfig {
            enable_request_id: true,
            response_headers_timeout_ms: Some(1_000),
            max_body_size: Some(100),
            rate_limit: Some(RateLimitConfig::default()),
            ..protected()
        };
        let mut resolver = resolver(&config);
        let own = Route {
            request_id: Some(RequestIdConfig { enabled: false }),
            request_timeout_secs: Some(60),
            body_limit: Some(5_000),
            rate_limit: Some(RateLimitConfig::default()),
            api_key_auth: Some(ApiKeyConfig::from_keys(["route-key"])),
            ..route("/own")
        };

        let own = resolve(&mut resolver, &own);
        let server = resolver.default_policy();

        assert!(!own.request_id);
        assert_eq!(own.timeout, Some(Duration::from_secs(60)));
        assert_eq!(own.body_limit, Some(5_000));
        let (Some(own_limit), Some(server_limit)) = (&own.rate_limit, &server.rate_limit) else {
            panic!("both policies have a limiter");
        };
        assert!(!Arc::ptr_eq(own_limit, server_limit));
        let (Some(own_key), Some(server_key)) = (&own.api_key, &server.api_key) else {
            panic!("both policies have a verifier");
        };
        assert!(!Arc::ptr_eq(own_key, server_key));
    }

    #[test]
    fn a_timeout_of_zero_on_a_route_turns_the_one_of_the_server_off() {
        let mut resolver = resolver(&ServerConfig::default());
        let mut policy_with = |request_timeout_secs, stream_idle_timeout_ms| {
            let route = Route {
                request_timeout_secs,
                stream_idle_timeout_ms,
                ..route("/timed")
            };
            resolve(&mut resolver, &route)
        };

        let inherited = policy_with(None, None);
        let own = policy_with(Some(5), Some(1_500));
        let off = policy_with(Some(0), Some(0));

        assert_eq!(inherited.timeout, Some(Duration::from_secs(30)));
        assert_eq!(inherited.stream_idle_timeout, Some(Duration::from_secs(60)));
        assert_eq!(own.timeout, Some(Duration::from_secs(5)));
        assert_eq!(own.stream_idle_timeout, Some(Duration::from_millis(1_500)));
        assert_eq!(off.timeout, None);
        assert_eq!(off.stream_idle_timeout, None);
    }

    #[test]
    fn an_invalid_setting_of_a_route_names_the_route() {
        let invalid = Route {
            rate_limit: Some(RateLimitConfig {
                requests: 0,
                ..RateLimitConfig::default()
            }),
            ..route("/limited")
        };

        let error = resolver(&ServerConfig::default())
            .resolve(RouteFamily::User, "/limited", &invalid)
            .err()
            .expect("a limit of zero requests is invalid");

        assert_eq!(
            error.to_string(),
            "routes[GET /limited].rate_limit.requests: must be at least 1"
        );
    }

    #[test]
    #[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
    fn a_public_route_loses_the_credentials_of_the_server_only() {
        let config = ServerConfig {
            public_routes: vec![
                "/health".to_string(),
                "/orders/{id:int}".to_string(),
                "/own".to_string(),
            ],
            ..protected()
        };
        let mut resolver = resolver(&config);
        let own = Route {
            api_key_auth: Some(ApiKeyConfig::from_keys(["route-key"])),
            ..route("/own")
        };

        assert!(resolve(&mut resolver, &route("/health")).api_key.is_none());
        assert!(resolve(&mut resolver, &route("/orders/{id:int}")).api_key.is_none());
        assert!(resolve(&mut resolver, &route("/other")).api_key.is_some());
        let own = resolve(&mut resolver, &own);
        assert!(own.public);
        assert!(own.jwt.is_none());
        assert!(own.api_key.is_some());
        assert!(resolver.check_public_routes().is_ok());
    }

    #[test]
    fn a_public_route_with_authorization_keeps_the_token_check_of_the_server() {
        let config = ServerConfig {
            jwt_auth: Some(JwtConfig::from_secret("a-test-secret-that-has-32-bytes!")),
            public_routes: vec!["/admin".to_string(), "/health".to_string()],
            ..protected()
        };
        let mut resolver = resolver(&config);
        let admin = Route {
            authorization: Some(AuthorizationConfig::default()),
            ..route("/admin")
        };

        let admin = resolve(&mut resolver, &admin);

        assert!(admin.jwt.is_some());
        assert!(admin.api_key.is_none());
        assert!(resolve(&mut resolver, &route("/health")).jwt.is_none());
    }

    #[test]
    fn a_public_prefix_stands_for_the_paths_below_it() {
        let config = ServerConfig {
            public_routes: vec!["/docs/*".to_string()],
            ..protected()
        };
        let mut resolver = resolver(&config);
        let mut is_public = |path| resolver.resolve_service(RouteFamily::Documentation, path).public;

        assert!(is_public("/docs/openapi.json"));
        assert!(is_public("/docs/{*path}"));
        assert!(!is_public("/docs"));
        assert!(!is_public("/docs-internal"));
        assert!(!is_public("/{*path}"));
    }

    #[test]
    fn a_health_endpoint_is_public_without_being_listed() {
        let mut resolver = resolver(&protected());

        let health = resolver.resolve_service(RouteFamily::Health, "/readyz");

        assert!(health.public);
        assert!(health.jwt.is_none());
        assert!(health.api_key.is_none());
    }

    #[test]
    fn a_public_route_that_matches_nothing_is_an_error() {
        let config = ServerConfig {
            public_routes: vec!["/health".to_string(), "/missing".to_string()],
            ..protected()
        };
        let mut resolver = resolver(&config);
        resolve(&mut resolver, &route("/health"));

        let error = resolver.check_public_routes().expect_err("no route is /missing");

        assert!(matches!(error, BuildError::UnknownPublicRoute { pattern } if pattern == "/missing"));
    }

    #[test]
    fn a_request_without_a_route_has_the_default_policy() {
        let resolver = resolver(&protected());
        let table = table(Vec::new(), resolver.default_policy());

        for path in [None, Some("/attached")] {
            let policy = table.for_request(path, &Method::GET, &HeaderMap::new());
            assert!(Arc::ptr_eq(policy, table.default_policy()));
            assert!(policy.api_key.is_some());
        }
    }

    #[test]
    fn a_method_without_a_route_has_the_default_policy() {
        let config = ServerConfig {
            public_routes: vec!["/items".to_string()],
            ..protected()
        };
        let mut resolver = resolver(&config);
        let get = resolve(&mut resolver, &route("/items"));
        let table = table(
            vec![(Some(Method::GET), "/items", Arc::clone(&get))],
            resolver.default_policy(),
        );
        let policy = |method: Method| table.for_request(Some("/items"), &method, &HeaderMap::new());

        assert!(Arc::ptr_eq(policy(Method::GET), &get));
        assert!(Arc::ptr_eq(policy(Method::HEAD), &get));
        assert!(Arc::ptr_eq(policy(Method::DELETE), table.default_policy()));
        assert!(Arc::ptr_eq(policy(Method::OPTIONS), table.default_policy()));
    }

    #[test]
    fn a_route_for_every_method_has_one_policy() {
        let mut resolver = resolver(&ServerConfig::default());
        let files = resolver.resolve_service(RouteFamily::StaticFiles, "/files/{*path}");
        let table = table(
            vec![(None, "/files/{*path}", Arc::clone(&files))],
            resolver.default_policy(),
        );

        let policy = table.for_request(Some("/files/{*path}"), &Method::DELETE, &HeaderMap::new());

        assert!(Arc::ptr_eq(policy, &files));
    }

    #[test]
    fn a_preflight_has_the_policy_of_the_method_it_asks_for() {
        let mut resolver = resolver(&ServerConfig::default());
        let get = resolve(
            &mut resolver,
            &Route {
                cors: Some(cors()),
                ..route("/items")
            },
        );
        let post = resolve(
            &mut resolver,
            &Route {
                cors: Some(cors()),
                ..route("/items")
            },
        );
        let delete = resolve(&mut resolver, &route("/items"));
        let table = table(
            vec![
                (Some(Method::GET), "/items", Arc::clone(&get)),
                (Some(Method::POST), "/items", Arc::clone(&post)),
                (Some(Method::DELETE), "/items", delete),
            ],
            resolver.default_policy(),
        );
        let preflight = |requested: Option<&'static str>| {
            let headers = requested
                .map(|method| (ACCESS_CONTROL_REQUEST_METHOD, HeaderValue::from_static(method)))
                .into_iter()
                .collect();
            Arc::clone(table.for_request(Some("/items"), &Method::OPTIONS, &headers))
        };

        assert!(Arc::ptr_eq(&preflight(Some("POST")), &post));
        assert!(Arc::ptr_eq(&preflight(Some("DELETE")), &get));
        assert!(Arc::ptr_eq(&preflight(None), &get));
    }

    #[test]
    fn a_route_runs_the_hooks_of_the_server_and_names_only_registered_ones() {
        let mut hooks = LifecycleHooks::new();
        hooks.add_on_request(request_hook("audit", |request| async move {
            Ok(HookOutcome::Continue(request))
        }));
        let hooks = Arc::new(hooks);
        let reference = |name: &str| LifecycleHookRef {
            name: name.to_string(),
            handler: name.to_string(),
            dependencies: Vec::new(),
            config: None,
            order: None,
        };
        let known = LifecycleHooksConfig {
            on_request: vec![reference("audit")],
            ..LifecycleHooksConfig::default()
        };
        let wrong_phase = LifecycleHooksConfig {
            pre_handler: vec![reference("audit")],
            ..LifecycleHooksConfig::default()
        };

        for selection in [None, Some(&known)] {
            let resolved = resolve_hooks("GET /items", &hooks, selection).expect("known hooks");
            assert_eq!(resolved.on_request_hooks().len(), 1);
        }
        let error = resolve_hooks("GET /items", &hooks, Some(&wrong_phase)).expect_err("a hook of another phase");
        assert!(matches!(
            error,
            BuildError::UnknownHook { route, phase: LifecycleHookPhase::PreHandler, name }
                if route == "GET /items" && name == "audit"
        ));
    }
}
