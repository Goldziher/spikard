//! The checks that an operation gets for its security requirements.
//!
//! The runtime verifies a JWT in the `Authorization` header and an API key in another header. Every
//! other scheme gets a function in the file of the user, which refuses the request until it is written.

use indexmap::IndexMap;
use serde::Serialize;

use super::{Inputs, Profile, credentials};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics};
use crate::ir::{
    Api, ApiKeyLocation, Docs, Operation, Parameter, ParameterEncoding, ParameterLocation, Schema, SchemeUse,
    SecurityRequirement, SecuritySchemeKind, Type,
};

/// What the application has to supply for a scheme that the runtime checks.
#[derive(Serialize)]
pub(super) struct Credential {
    /// The scheme in the document.
    scheme: String,
    /// `jwt` or `api_key`.
    kind: &'static str,
    name: Escaped,
    /// The environment variable that the user's file reads.
    variable: Escaped,
    /// Its value in the generated tests.
    sample: &'static str,
}

/// The function of the user that checks a scheme.
#[derive(Serialize)]
pub(super) struct Hook {
    scheme: String,
    /// The mechanism, for the documentation.
    mechanism: String,
    name: Escaped,
}

/// The checks of one operation. All of them have to succeed.
#[derive(Serialize, Default)]
pub(super) struct Checks {
    /// The [`Credential`] of the token.
    jwt: Option<Escaped>,
    /// The roles that the token has to name.
    roles: Vec<String>,
    api_key: Option<ApiKeyCheck>,
    hooks: Vec<HookCall>,
    /// The arguments that a route needs only to hand them to a hook.
    arguments: Vec<Argument>,
}

/// A header of a request.
#[derive(Serialize)]
pub(super) struct Header {
    pub(super) name: String,
    pub(super) value: String,
}

impl Checks {
    /// The headers of a request that the runtime lets in when the application has the samples of
    /// [`Credential`]. `None` when a function of the user decides, because its answer is not known.
    pub(super) fn sample_headers(&self) -> Option<Vec<Header>> {
        if !self.hooks.is_empty() {
            return None;
        }
        let mut headers = Vec::new();
        if self.jwt.is_some() {
            headers.push(Header {
                name: "Authorization".to_owned(),
                value: credentials::bearer(&self.roles)?,
            });
        }
        if let Some(check) = &self.api_key {
            headers.push(Header {
                name: check.header.clone(),
                value: credentials::KEY.to_owned(),
            });
        }
        Some(headers)
    }

    /// What the generated code uses for these checks, for its imports.
    pub(super) fn uses(&self) -> impl Iterator<Item = &'static str> {
        let checks = [
            (self.jwt.is_some(), "jwt"),
            (self.api_key.is_some(), "api_key"),
            (!self.roles.is_empty(), "roles"),
        ];
        checks
            .into_iter()
            .filter_map(|(used, name)| used.then_some(name))
            .chain(self.arguments.iter().map(|argument| argument.location))
    }
}

#[derive(Serialize)]
struct ApiKeyCheck {
    /// The [`Credential`] with the keys.
    name: Escaped,
    header: String,
}

#[derive(Serialize)]
struct HookCall {
    name: Escaped,
    scopes: Vec<String>,
    /// The argument with the credential. `None` when the hook reads it from the request, or when the
    /// runtime does not pass it.
    credential: Option<Escaped>,
    /// Whether the annotation of that argument is a marker, not the type of the value.
    marked: bool,
}

/// An argument of a route: a value from the request.
#[derive(Serialize, Clone)]
pub(super) struct Argument {
    pub(super) name: Escaped,
    #[serde(skip)]
    pub(super) wire: String,
    /// `path`, `query`, `header` or `cookie`.
    pub(super) location: &'static str,
}

/// Collects the credentials and the hooks of the application, one operation at a time.
pub(super) struct Security<'a> {
    api: &'a Api,
    profile: &'a Profile,
    names: Scope,
    variables: Scope,
    credentials: IndexMap<&'a str, Credential>,
    hooks: IndexMap<&'a str, Hook>,
}

/// How the schemes of one alternative are checked.
#[derive(Default)]
struct Plan<'a> {
    jwt: Option<&'a SchemeUse>,
    /// The scheme and its header.
    api_key: Option<(&'a SchemeUse, &'a str)>,
    hooks: Vec<&'a SchemeUse>,
}

impl<'a> Security<'a> {
    pub(super) fn new(api: &'a Api, profile: &'a Profile) -> Self {
        Self {
            api,
            profile,
            names: Scope::new(profile.language),
            variables: Scope::new(profile.language),
            credentials: IndexMap::new(),
            hooks: IndexMap::new(),
        }
    }

    pub(super) fn into_parts(self) -> (Vec<Credential>, Vec<Hook>) {
        (
            self.credentials.into_values().collect(),
            self.hooks.into_values().collect(),
        )
    }

    /// The checks for `operation`, whose route has `arguments` already.
    pub(super) fn checks(
        &mut self,
        operation: &'a Operation,
        arguments: &[Argument],
        functions: &mut Scope,
        diagnostics: &mut Diagnostics,
    ) -> Checks {
        let Some(requirement) = self.accepted(operation, diagnostics) else {
            return Checks::default();
        };
        let plan = self.plan(requirement);
        let mut checks = Checks {
            jwt: plan.jwt.map(|scheme| self.credential(&scheme.scheme, "jwt")),
            roles: plan.jwt.map(|scheme| scheme.scopes.clone()).unwrap_or_default(),
            api_key: plan.api_key.map(|(scheme, header)| ApiKeyCheck {
                name: self.credential(&scheme.scheme, "api_key"),
                header: header.to_owned(),
            }),
            ..Checks::default()
        };
        for scheme in plan.hooks {
            let name = self.hook(&scheme.scheme, functions, diagnostics);
            let argument = self.argument(&scheme.scheme, arguments, &mut checks.arguments);
            checks.hooks.push(HookCall {
                name,
                scopes: scheme.scopes.clone(),
                marked: argument.as_ref().is_some_and(|argument| argument.location == "query"),
                credential: argument.map(|argument| argument.name),
            });
        }
        checks
    }

    /// The alternative that a caller has to satisfy. `None` when a caller can be anonymous.
    fn accepted(&self, operation: &'a Operation, diagnostics: &mut Diagnostics) -> Option<&'a SecurityRequirement> {
        let alternatives = &operation.security;
        if alternatives.iter().any(|alternative| alternative.schemes.is_empty()) {
            if alternatives.len() > 1 {
                diagnostics.push(
                    DiagnosticKind::Unsupported,
                    &operation.pointer,
                    "the credentials are optional, so they are not checked and the handler does not learn who calls",
                );
            }
            return None;
        }
        let accepted = alternatives
            .iter()
            .find(|&alternative| self.plan(alternative).hooks.is_empty())
            .or_else(|| alternatives.first())?;
        if alternatives.len() > 1 {
            let schemes: Vec<_> = accepted
                .schemes
                .iter()
                .map(|scheme| format!("`{}`", scheme.scheme))
                .collect();
            diagnostics.push(
                DiagnosticKind::Unsupported,
                &operation.pointer,
                format!(
                    "the runtime accepts one alternative of `security`, which is {}",
                    schemes.join(" with ")
                ),
            );
        }
        Some(accepted)
    }

    fn plan(&self, requirement: &'a SecurityRequirement) -> Plan<'a> {
        let mut plan = Plan::default();
        for scheme in &requirement.schemes {
            match self.api.security_schemes.get(&scheme.scheme).map(|scheme| &scheme.kind) {
                Some(SecuritySchemeKind::HttpBearer { format }) if plan.jwt.is_none() && is_jwt(format.as_deref()) => {
                    plan.jwt = Some(scheme);
                }
                // The runtime does not know the roles of a key.
                Some(SecuritySchemeKind::ApiKey {
                    location: ApiKeyLocation::Header,
                    name,
                }) if plan.api_key.is_none() && scheme.scopes.is_empty() => {
                    plan.api_key = Some((scheme, name.as_str()))
                }
                _ => plan.hooks.push(scheme),
            }
        }
        plan
    }

    fn credential(&mut self, scheme: &'a str, kind: &'static str) -> Escaped {
        let Self {
            names,
            variables,
            credentials,
            ..
        } = self;
        credentials
            .entry(scheme)
            .or_insert_with(|| {
                let (suffix, sample) = if kind == "jwt" {
                    ("jwt secret", credentials::SECRET)
                } else {
                    ("keys", credentials::KEY)
                };
                Credential {
                    scheme: scheme.to_owned(),
                    kind,
                    name: names.claim(scheme, IdentifierKind::Variable),
                    variable: variables.claim(&format!("{scheme} {suffix}"), IdentifierKind::Constant),
                    sample,
                }
            })
            .name
            .clone()
    }

    fn hook(&mut self, scheme: &'a str, functions: &mut Scope, diagnostics: &mut Diagnostics) -> Escaped {
        if let Some(hook) = self.hooks.get(scheme) {
            return hook.name.clone();
        }
        let mechanism = self
            .api
            .security_schemes
            .get(scheme)
            .map_or_else(|| "undeclared".to_owned(), |scheme| mechanism(&scheme.kind));
        let name = functions.claim(&format!("authorize {scheme}"), IdentifierKind::Function);
        let pointer = format!(
            "/components/securitySchemes/{}",
            scheme.replace('~', "~0").replace('/', "~1")
        );
        diagnostics.push(
            DiagnosticKind::Unsupported,
            &pointer,
            format!(
                "the runtime does not check `{scheme}` ({mechanism}) for this API; `{name}` in your handlers has to, and \
                 refuses every request until you write it"
            ),
        );
        if self.profile.language == Language::Python && self.parameter(scheme).is_none() {
            diagnostics.push(
                DiagnosticKind::Unsupported,
                &pointer,
                format!("the runtime does not pass the credential of `{scheme}` to `{name}`"),
            );
        }
        self.hooks.insert(
            scheme,
            Hook {
                scheme: scheme.to_owned(),
                mechanism,
                name: name.clone(),
            },
        );
        name
    }

    /// The argument that holds the credential for a hook, in a language whose handlers get no request.
    fn argument(&self, scheme: &str, arguments: &[Argument], added: &mut Vec<Argument>) -> Option<Argument> {
        let Inputs::Arguments(argument) = self.profile.inputs else {
            return None;
        };
        if self.profile.language != Language::Python {
            return None;
        }
        let parameter = self.parameter(scheme)?;
        let location = match parameter.location {
            ParameterLocation::Query => "query",
            ParameterLocation::Cookie => "cookie",
            _ => "header",
        };
        if let Some(known) = arguments.iter().chain(added.iter()).find(|known| {
            known.location == location
                && (known.wire == parameter.name
                    || location == "header" && known.wire.eq_ignore_ascii_case(&parameter.name))
        }) {
            return Some(known.clone());
        }
        let mut names = Scope::new(self.profile.language);
        for name in super::ARGUMENT_NAMES {
            names.reserve(name);
        }
        for known in arguments.iter().chain(added.iter()) {
            names.reserve(known.name.as_str());
        }
        let name = argument(&parameter, &mut names).ok()?;
        let argument = Argument {
            name,
            wire: parameter.name,
            location,
        };
        added.push(argument.clone());
        Some(argument)
    }

    /// Where a scheme puts its credential, if an argument of its own can hold it.
    fn parameter(&self, scheme: &str) -> Option<Parameter> {
        let (name, location) = match &self.api.security_schemes.get(scheme)?.kind {
            SecuritySchemeKind::ApiKey { location, name } => (
                name.as_str(),
                match location {
                    ApiKeyLocation::Header => ParameterLocation::Header,
                    ApiKeyLocation::Query => ParameterLocation::Query,
                    ApiKeyLocation::Cookie => ParameterLocation::Cookie,
                },
            ),
            SecuritySchemeKind::MutualTls | SecuritySchemeKind::Other { .. } => return None,
            _ => ("Authorization", ParameterLocation::Header),
        };
        let parameter = Parameter {
            name: name.to_owned(),
            location,
            required: false,
            schema: Schema::new(Type::String { format: None }),
            encoding: ParameterEncoding::Json,
            docs: Docs::default(),
        };
        let Inputs::Arguments(argument) = self.profile.inputs else {
            return None;
        };
        argument(&parameter, &mut Scope::new(self.profile.language))
            .is_ok()
            .then_some(parameter)
    }
}

fn is_jwt(format: Option<&str>) -> bool {
    format.is_none_or(|format| format.eq_ignore_ascii_case("jwt"))
}

fn mechanism(kind: &SecuritySchemeKind) -> String {
    match kind {
        SecuritySchemeKind::HttpBearer { format } => match format {
            Some(format) => format!("a bearer token in the format {format}"),
            None => "a bearer token".to_owned(),
        },
        SecuritySchemeKind::HttpBasic => "HTTP Basic".to_owned(),
        SecuritySchemeKind::HttpOther { scheme } => format!("HTTP {scheme}"),
        SecuritySchemeKind::ApiKey { location, .. } => match location {
            ApiKeyLocation::Header => "an API key in a header".to_owned(),
            ApiKeyLocation::Query => "an API key in the query".to_owned(),
            ApiKeyLocation::Cookie => "an API key in a cookie".to_owned(),
        },
        SecuritySchemeKind::OAuth2 { .. } => "OAuth 2.0".to_owned(),
        SecuritySchemeKind::OpenIdConnect { .. } => "OpenID Connect".to_owned(),
        SecuritySchemeKind::MutualTls => "mutual TLS".to_owned(),
        SecuritySchemeKind::Other { name } => name.clone(),
    }
}
