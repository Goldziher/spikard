//! The table of every route the server has, whatever registered it.
//!
//! Phase one of the router build fills the table. Phase two, in `stack.rs`, turns it into a router and applies the
//! pipeline of ADR 0028 once. A route that is not in the table does not exist. The routes of an attached Axum router
//! are the exception: axum does not list them, so the table keeps the router itself.

use super::layers::LayerState;
use super::pipeline::RouteRuntime;
use super::policy::RoutePolicy;
use crate::error::{BuildError, Error};
use axum::Router as AxumRouter;
use axum::http::Method;
use axum::routing::{MethodFilter, MethodRouter, any, on};
use spikard_core::type_hints::strip_type_hints;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

/// `matchit` panics on a template with 26 named parameters.
const MAX_PARAMETERS: usize = 25;

macro_rules! route_families {
    ($($(#[doc = $doc:expr])* $(#[cfg($cfg:meta)])? $family:ident),+ $(,)?) => {
        /// What registered a route.
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        #[cfg_attr(
            not(test),
            allow(dead_code, reason = "only a test names the families that have no entry in the table")
        )]
        pub enum RouteFamily {
            $($(#[doc = $doc])* $(#[cfg($cfg)])? $family,)+
        }

        impl RouteFamily {
            /// Every family, for the coverage test.
            #[cfg(test)]
            pub(crate) const ALL: &[Self] = &[$($(#[cfg($cfg)])? Self::$family),+];
        }
    };
}

route_families! {
    /// A handler of the application
    User,
    /// A handler of the application whose one response is known when the router is built
    StaticResponse,
    /// The JSON-RPC endpoint
    JsonRpc,
    /// The MCP endpoint
    #[cfg(feature = "mcp")]
    Mcp,
    /// An `OpenAPI`, `AsyncAPI` or `OpenRPC` document, or a page that shows one
    Documentation,
    /// The liveness or the readiness endpoint, which every client reaches without credentials
    Health,
    /// A directory of static files
    StaticFiles,
    /// A stream of server-sent events
    ServerSentEvents,
    /// A WebSocket handshake
    WebSocket,
    /// A router that the application built with axum
    Attached,
    /// A gRPC call, which is recognized by its content type and not by its path
    Grpc,
    /// The 404 and 405 responses
    Fallback,
}

impl RouteFamily {
    /// Whether the endpoint makes calls of other routes, so that the token of its request pays for the first of them.
    pub(crate) const fn carries_calls(self) -> bool {
        match self {
            Self::JsonRpc => true,
            #[cfg(feature = "mcp")]
            Self::Mcp => true,
            _ => false,
        }
    }
}

/// The position of a route in its [`RouteTable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RouteId(usize);

/// What answers the requests of a route, inside steps 1 to 8 of the pipeline.
pub enum Endpoint {
    /// Steps 9 to 13 around a [`Handler`](crate::Handler)
    Handler(Arc<RouteRuntime>),
    /// A handshake that takes over the connection. Step 9 does not apply to it.
    Upgrade(MethodRouter),
    /// A service that reads the request itself. Step 9 applies to it.
    Service(MethodRouter),
    /// A service that calls other routes through their steps, so it is built with the state of the steps. Step 9
    /// applies to it.
    #[cfg_attr(not(feature = "mcp"), allow(dead_code, reason = "only the MCP endpoint is one"))]
    Deferred(Box<dyn FnOnce(&LayerState) -> MethodRouter + Send>),
}

/// One method of one path.
pub struct RouteEntry {
    #[cfg(test)]
    pub(crate) id: RouteId,
    pub(crate) family: RouteFamily,
    /// `None` when the endpoint accepts every method or answers 405 itself
    pub(crate) method: Option<Method>,
    /// The path as axum matches it, without type hints
    pub(crate) template: Arc<str>,
    pub(crate) endpoint: Endpoint,
    pub(crate) policy: Arc<RoutePolicy>,
}

/// A route that [`RouteTable::insert`] adds.
pub struct NewRoute {
    pub(crate) family: RouteFamily,
    pub(crate) method: Option<Method>,
    pub(crate) template: String,
    pub(crate) endpoint: Endpoint,
    pub(crate) policy: Arc<RoutePolicy>,
}

/// Every route of a server.
#[derive(Default)]
pub struct RouteTable {
    entries: Vec<RouteEntry>,
    attached: Vec<AxumRouter>,
    by_template: HashMap<Arc<str>, Vec<RouteId>>,
    /// The template for each shape, to find two templates that differ in the names of their parameters only
    shapes: HashMap<String, Arc<str>>,
    /// The kind of wildcard at each position, to find a catch-all that competes with a parameter
    wildcards: HashMap<String, (WildcardKind, Arc<str>)>,
}

impl RouteTable {
    /// Add a route.
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidRoute`] for a path that axum would panic on, which includes a path that conflicts with
    /// one in the table, and [`BuildError::DuplicateRoute`] for a method and path that the table has.
    pub(crate) fn insert(&mut self, route: NewRoute) -> Result<RouteId, BuildError> {
        let invalid = |reason: String| BuildError::InvalidRoute {
            method: method_label(route.method.as_ref()),
            path: route.template.clone(),
            reason,
        };
        let shape = TemplateShape::parse(&route.template).map_err(invalid)?;
        if let Some(existing) = self.conflicting_template(&route.template, &shape) {
            return Err(invalid(format!("it conflicts with the path {existing}")));
        }
        if self.is_taken(&route.template, route.method.as_ref()) {
            return Err(BuildError::DuplicateRoute {
                method: method_label(route.method.as_ref()),
                path: route.template,
            });
        }
        Ok(self.push(route, shape))
    }

    /// Check that no attached router has a route that conflicts with one of another router or of the table.
    ///
    /// Returns the attached routers as one router, for [`add_trailing_slash_routes`](Self::add_trailing_slash_routes).
    ///
    /// # Errors
    ///
    /// [`BuildError::InvalidRoute`] with the reason that axum gives. The method and the path are `*` for a conflict
    /// between two attached routers.
    pub(crate) fn check_attached(&self) -> Result<AxumRouter, BuildError> {
        let mut attached = AxumRouter::new();
        for router in &self.attached {
            attached = merge(attached, router.clone().reset_fallback()).map_err(|reason| BuildError::InvalidRoute {
                method: method_label(None),
                path: "*".to_string(),
                reason: format!("two attached routers conflict: {reason}"),
            })?;
        }
        if !self.attached.is_empty() {
            for entry in &self.entries {
                let route = placeholder(&entry.template, entry.method.as_ref(), &entry.endpoint);
                let _merged = merge(attached.clone(), route).map_err(|reason| BuildError::InvalidRoute {
                    method: method_label(entry.method.as_ref()),
                    path: entry.template.to_string(),
                    reason: format!("it conflicts with an attached router: {reason}"),
                })?;
            }
        }
        Ok(attached)
    }

    /// Serve each handler route at its path with a trailing slash too, unless that path is a route of its own.
    ///
    /// Call this after the last [`insert`](Self::insert), so that a route of the application wins. `attached` is the
    /// result of [`check_attached`](Self::check_attached); its routes win too.
    pub(crate) fn add_trailing_slash_routes(&mut self, attached: &AxumRouter) {
        let twins: Vec<NewRoute> = self
            .entries
            .iter()
            .filter(|entry| !entry.template.ends_with('/') && !entry.template.contains("{*"))
            .filter_map(|entry| match &entry.endpoint {
                Endpoint::Handler(runtime) => Some(NewRoute {
                    family: entry.family,
                    method: entry.method.clone(),
                    template: format!("{}/", entry.template),
                    endpoint: Endpoint::Handler(Arc::clone(runtime)),
                    policy: Arc::clone(&entry.policy),
                }),
                Endpoint::Upgrade(_) | Endpoint::Service(_) | Endpoint::Deferred(_) => None,
            })
            .collect();
        for twin in twins {
            let route = placeholder(&twin.template, twin.method.as_ref(), &twin.endpoint);
            if !self.attached.is_empty() && merge(attached.clone(), route).is_err() {
                continue;
            }
            // An error means that the application has a route at this path, and that one stays. ~keep
            let _ = self.insert(twin);
        }
    }

    /// Serve the routes of a router that the application built. Its fallback is not used.
    pub(crate) fn attach(&mut self, router: AxumRouter) {
        self.attached.push(router);
    }

    /// Every route in the order of registration, without those of the attached routers.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &RouteEntry> {
        self.entries.iter()
    }

    /// The runtime of a handler route. `None` for a route without a handler.
    #[cfg(test)]
    pub(crate) fn runtime(&self, id: RouteId) -> Option<&Arc<RouteRuntime>> {
        match &self.entries.get(id.0)?.endpoint {
            Endpoint::Handler(runtime) => Some(runtime),
            Endpoint::Upgrade(_) | Endpoint::Service(_) | Endpoint::Deferred(_) => None,
        }
    }

    /// The policy of a route.
    #[cfg(test)]
    pub(crate) fn policy_for(&self, id: RouteId) -> Option<&Arc<RoutePolicy>> {
        self.entries.get(id.0).map(|entry| &entry.policy)
    }

    /// The entries and the attached routers, for phase two.
    pub(crate) fn into_parts(self) -> (Vec<RouteEntry>, Vec<AxumRouter>) {
        (self.entries, self.attached)
    }

    fn is_taken(&self, template: &str, method: Option<&Method>) -> bool {
        self.by_template
            .get(template)
            .into_iter()
            .flatten()
            .filter_map(|id| self.entries.get(id.0))
            .any(|entry| match (&entry.method, method) {
                (Some(existing), Some(method)) => existing == method,
                _ => true,
            })
    }

    fn conflicting_template(&self, template: &str, shape: &TemplateShape) -> Option<&Arc<str>> {
        let same_shape = self.shapes.get(&shape.text).filter(|existing| ***existing != *template);
        same_shape.or_else(|| {
            shape.wildcards.iter().find_map(|(position, kind)| {
                self.wildcards
                    .get(position)
                    .filter(|(existing, _)| existing != kind)
                    .map(|(_, template)| template)
            })
        })
    }

    fn push(&mut self, route: NewRoute, shape: TemplateShape) -> RouteId {
        let id = RouteId(self.entries.len());
        let template: Arc<str> = Arc::from(route.template);
        self.by_template.entry(Arc::clone(&template)).or_default().push(id);
        for (position, kind) in shape.wildcards {
            self.wildcards
                .entry(position)
                .or_insert_with(|| (kind, Arc::clone(&template)));
        }
        self.shapes.entry(shape.text).or_insert_with(|| Arc::clone(&template));
        self.entries.push(RouteEntry {
            #[cfg(test)]
            id,
            family: route.family,
            method: route.method,
            template,
            endpoint: route.endpoint,
            policy: route.policy,
        });
        id
    }
}

/// A router with one route that conflicts with the same routes as the one that phase two builds.
fn placeholder(template: &str, method: Option<&Method>, endpoint: &Endpoint) -> AxumRouter {
    let service = match endpoint {
        Endpoint::Upgrade(service) | Endpoint::Service(service) => service.clone(),
        Endpoint::Handler(_) | Endpoint::Deferred(_) => method
            .and_then(|method| MethodFilter::try_from(method.clone()).ok())
            .map_or_else(|| any(|| async {}), |filter| on(filter, || async {})),
    };
    AxumRouter::new().route(template, service)
}

/// Merge two routers. Axum cannot list the routes of a router and panics on a conflict, so the message of the panic
/// is the only way to learn about one.
fn merge(router: AxumRouter, other: AxumRouter) -> Result<AxumRouter, String> {
    catch_unwind(AssertUnwindSafe(|| router.merge(other))).map_err(|payload| {
        match Error::from_panic(payload.as_ref()) {
            Error::Panic { message } => message,
            error => error.to_string(),
        }
    })
}

/// The template of a path that the application registered: without type hints and with a leading `/`.
pub fn template_of(path: &str) -> String {
    let template = strip_type_hints(path);
    if template.starts_with('/') {
        template
    } else {
        format!("/{template}")
    }
}

/// The name of a method in an error message; `*` is any method.
pub fn method_label(method: Option<&Method>) -> String {
    method.map_or("*", Method::as_str).to_string()
}

/// Why `template` cannot be a path, or `Ok`.
pub fn check_template(template: &str) -> Result<(), String> {
    TemplateShape::parse(template).map(drop)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WildcardKind {
    Parameter,
    CatchAll,
}

/// A template without the names of its parameters.
#[derive(Debug, PartialEq, Eq)]
struct TemplateShape {
    text: String,
    /// What precedes each wildcard, and its kind
    wildcards: Vec<(String, WildcardKind)>,
}

impl TemplateShape {
    /// Parse a template with the rules of axum, which panics where this returns the reason.
    fn parse(template: &str) -> Result<Self, String> {
        if !template.starts_with('/') {
            return Err("the path must start with `/`".to_string());
        }
        if let Some(segment) = template.split('/').find(|segment| segment.starts_with([':', '*'])) {
            return Err(format!(
                "the segment `{segment}` uses the old syntax; write `{{name}}` or `{{*name}}`"
            ));
        }

        let mut text = String::with_capacity(template.len());
        let mut wildcards = Vec::new();
        let mut rest = template;
        while let Some(index) = rest.find(['{', '}']) {
            let (literal, tail) = rest.split_at(index);
            text.push_str(literal);
            if let Some(escaped) = ["{{", "}}"].into_iter().find(|brace| tail.starts_with(brace)) {
                text.push_str(escaped);
                rest = &tail[escaped.len()..];
                continue;
            }

            let (name, after) = tail
                .strip_prefix('{')
                .and_then(|tail| tail.split_once('}'))
                .ok_or_else(|| "a brace has no counterpart".to_string())?;
            let (kind, name) = name
                .strip_prefix('*')
                .map_or((WildcardKind::Parameter, name), |name| (WildcardKind::CatchAll, name));
            if name.is_empty() || name.contains(['/', '*', '{']) {
                return Err(format!("`{name}` is not a parameter name"));
            }
            match kind {
                WildcardKind::CatchAll if !after.is_empty() => {
                    return Err(format!("`{{*{name}}}` must be the end of the path"));
                }
                WildcardKind::Parameter if !after.is_empty() && !after.starts_with('/') => {
                    return Err(format!("`{{{name}}}` must be the end of its segment"));
                }
                _ => {}
            }

            wildcards.push((text.clone(), kind));
            text.push_str(match kind {
                WildcardKind::Parameter => "{}",
                WildcardKind::CatchAll => "{*}",
            });
            rest = after;
        }
        text.push_str(rest);

        if wildcards.len() > MAX_PARAMETERS {
            return Err(format!("the path has more than {MAX_PARAMETERS} parameters"));
        }
        Ok(Self { text, wildcards })
    }
}

#[cfg(test)]
mod tests {
    use super::super::layers::StepProbe;
    use super::super::policy::PolicyResolver;
    use super::*;
    use crate::ServerConfig;

    fn policy() -> Arc<RoutePolicy> {
        PolicyResolver::new(&ServerConfig::default())
            .expect("the default configuration is valid")
            .default_policy()
    }

    fn service(method: Option<Method>, template: &str) -> NewRoute {
        NewRoute {
            family: RouteFamily::Documentation,
            method,
            template: template.to_string(),
            endpoint: Endpoint::Service(MethodRouter::new()),
            policy: policy(),
        }
    }

    fn handler(method: Method, template: &str) -> NewRoute {
        let policy = policy();
        let route = crate::Route {
            path: template.to_string(),
            ..crate::Route::default()
        };
        let response = crate::StaticResponse {
            status: 200,
            headers: Vec::new(),
            body: bytes::Bytes::new(),
            content_type: axum::http::HeaderValue::from_static("text/plain"),
        };
        let runtime = RouteRuntime::new(
            route,
            Arc::new(crate::StaticResponseHandler::new(response)),
            Arc::clone(&policy),
            None,
            &crate::MultipartConfig::default(),
            StepProbe::default(),
        );
        NewRoute {
            family: RouteFamily::User,
            method: Some(method),
            template: template.to_string(),
            endpoint: Endpoint::Handler(Arc::new(runtime)),
            policy,
        }
    }

    fn table(templates: &[&str]) -> RouteTable {
        let mut table = RouteTable::default();
        for template in templates {
            table
                .insert(service(Some(Method::GET), template))
                .unwrap_or_else(|error| panic!("{template}: {error}"));
        }
        table
    }

    fn templates(table: &RouteTable) -> Vec<&str> {
        table.iter().map(|entry| entry.template.as_ref()).collect()
    }

    #[test]
    fn a_table_lists_its_routes_and_finds_them_by_id() {
        let mut table = RouteTable::default();
        let page = table.insert(service(Some(Method::GET), "/docs")).expect("a new route");
        let user = table.insert(handler(Method::POST, "/orders")).expect("a new route");

        assert_eq!(templates(&table), ["/docs", "/orders"]);
        assert!(table.runtime(page).is_none());
        assert!(table.runtime(user).is_some());
        assert_eq!(table.iter().map(|entry| entry.id).collect::<Vec<_>>(), [page, user]);
        assert!(table.policy_for(user).is_some());
        assert!(table.policy_for(RouteId(2)).is_none());
    }

    #[test]
    fn a_method_and_path_can_be_registered_once() {
        let mut table = table(&["/items"]);
        table
            .insert(service(Some(Method::POST), "/items"))
            .expect("another method");

        for method in [Some(Method::GET), None] {
            let label = method_label(method.as_ref());
            let error = table
                .insert(service(method, "/items"))
                .expect_err("a method that the path has");
            assert!(
                matches!(&error, BuildError::DuplicateRoute { method, path } if *method == label && path == "/items"),
                "{error}"
            );
        }
    }

    #[test]
    fn paths_that_match_the_same_requests_conflict() {
        for (first, second) in [
            ("/users/{id}", "/users/{name}"),
            ("/files/{*path}", "/files/{name}"),
            ("/files/{name}/raw", "/files/{*path}"),
            ("/{*path}", "/{*rest}"),
        ] {
            let mut table = table(&[first]);
            let error = table
                .insert(service(Some(Method::POST), second))
                .expect_err("a conflict");
            assert!(
                matches!(&error, BuildError::InvalidRoute { reason, .. } if reason.contains(first)),
                "{first} and {second}: {error}"
            );
        }
    }

    #[test]
    fn paths_with_different_wildcards_in_different_places_do_not_conflict() {
        table(&[
            "/",
            "/{*path}",
            "/users/{id}",
            "/users/{name}/orders",
            "/users/me",
            "/user_{name}",
            "/files",
            "/files/",
            "/files/{*path}",
            "/{{literal}}",
        ]);
    }

    #[test]
    fn a_path_that_axum_cannot_route_is_refused() {
        for template in [
            "",
            "items",
            "/:id",
            "/*rest",
            "/{}",
            "/{*}",
            "/{id",
            "/id}",
            "/{id}s",
            "/{a}{b}",
            "/{*rest}/x",
            "/{a/b}",
        ] {
            assert!(check_template(template).is_err(), "{template}");
        }
        assert!(check_template(&"/{x}".repeat(MAX_PARAMETERS)).is_ok());
        assert!(check_template(&"/{x}".repeat(MAX_PARAMETERS + 1)).is_err());
    }

    #[test]
    fn a_handler_route_also_answers_with_a_trailing_slash() {
        let mut table = RouteTable::default();
        for route in [
            handler(Method::GET, "/"),
            handler(Method::GET, "/items"),
            handler(Method::GET, "/files/{*path}"),
            service(Some(Method::GET), "/docs"),
        ] {
            table.insert(route).expect("a new route");
        }

        table.add_trailing_slash_routes(&AxumRouter::new());

        assert_eq!(templates(&table), ["/", "/items", "/files/{*path}", "/docs", "/items/"]);
    }

    #[test]
    fn a_registered_route_wins_over_a_generated_trailing_slash_route() {
        let mut table = RouteTable::default();
        for route in [
            handler(Method::GET, "/items"),
            handler(Method::POST, "/items"),
            handler(Method::GET, "/items/"),
        ] {
            table.insert(route).expect("a new route");
        }

        table.add_trailing_slash_routes(&AxumRouter::new());

        let with_slash: Vec<_> = table
            .iter()
            .filter(|entry| entry.template.as_ref() == "/items/")
            .map(|entry| entry.method.clone())
            .collect();
        assert_eq!(with_slash, [Some(Method::GET), Some(Method::POST)]);
    }

    fn attached(template: &str) -> AxumRouter {
        AxumRouter::new().route(template, axum::routing::get(|| async { "attached" }))
    }

    #[test]
    fn an_attached_route_that_conflicts_is_an_error() {
        let cases = [
            (handler(Method::GET, "/items"), "/items", true),
            (service(Some(Method::GET), "/files/{*path}"), "/files/{*rest}", true),
            (handler(Method::GET, "/items/{id}"), "/items/{name}", true),
            (handler(Method::POST, "/items"), "/items", false),
            (handler(Method::GET, "/items"), "/{*path}", false),
        ];
        for (route, template, conflicts) in cases {
            let path = route.template.clone();
            let mut table = RouteTable::default();
            table.insert(route).expect("a new route");
            table.attach(attached(template).fallback(|| async { "attached" }));

            match table.check_attached() {
                Ok(_) => assert!(!conflicts, "{path} and {template}"),
                Err(BuildError::InvalidRoute { path: found, .. }) => assert!(conflicts && found == path, "{path}"),
                Err(error) => panic!("{path} and {template}: {error}"),
            }
        }
    }

    #[test]
    fn two_attached_routers_that_conflict_are_an_error() {
        let mut table = RouteTable::default();
        table.attach(attached("/items"));
        table.attach(attached("/items"));

        let error = table.check_attached().expect_err("a conflict");

        assert!(
            matches!(&error, BuildError::InvalidRoute { reason, .. } if reason.contains("/items")),
            "{error}"
        );
    }

    #[test]
    fn an_attached_route_wins_over_a_generated_trailing_slash_route() {
        let mut table = RouteTable::default();
        for route in [handler(Method::GET, "/items"), handler(Method::POST, "/items")] {
            table.insert(route).expect("a new route");
        }
        table.attach(attached("/items/"));

        let attached = table.check_attached().expect("no conflict yet");
        table.add_trailing_slash_routes(&attached);

        let with_slash: Vec<_> = table
            .iter()
            .filter(|entry| entry.template.as_ref() == "/items/")
            .map(|entry| entry.method.clone())
            .collect();
        assert_eq!(with_slash, [Some(Method::POST)]);
    }

    #[test]
    #[allow(clippy::literal_string_with_formatting_args, reason = "route templates have braces")]
    fn a_registered_path_loses_its_type_hints() {
        assert_eq!(template_of("/orders/{id:int}"), "/orders/{id}");
        assert_eq!(template_of("orders"), "/orders");
        assert_eq!(template_of("/files/{name:path}"), "/files/{*name}");
    }
}
