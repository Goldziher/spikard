//! Security schemes and requirements.
//!
//! Anything malformed here is an error, never a diagnostic: a requirement that is left out would
//! generate an unprotected route.

use indexmap::IndexMap;

use super::{Frontend, Resolved};
use crate::error::Result;
use crate::frontend::document::At;
use crate::ir::{ApiKeyLocation, OAuthFlow, SchemeUse, SecurityRequirement, SecurityScheme, SecuritySchemeKind};

/// The document's schemes and its default requirements.
pub(super) struct Security {
    pub(super) schemes: IndexMap<String, SecurityScheme>,
    default: Vec<SecurityRequirement>,
}

impl Security {
    pub(super) fn new(root: &At<'_>, schemes: IndexMap<String, SecurityScheme>) -> Result<Self> {
        let default = requirements(root, &schemes)?.unwrap_or_default();
        Ok(Self { schemes, default })
    }

    /// The requirements of `operation`: its own if it declares any, even an empty list.
    pub(super) fn effective(&self, operation: &At<'_>) -> Result<Vec<SecurityRequirement>> {
        Ok(requirements(operation, &self.schemes)?.unwrap_or_else(|| self.default.clone()))
    }
}

fn requirements(
    owner: &At<'_>,
    schemes: &IndexMap<String, SecurityScheme>,
) -> Result<Option<Vec<SecurityRequirement>>> {
    let Some(security) = owner.get("security") else {
        return Ok(None);
    };
    let alternatives = security
        .items()?
        .iter()
        .map(|alternative| {
            let uses = alternative
                .entries()?
                .into_iter()
                .map(|(scheme, scopes)| {
                    if !schemes.contains_key(scheme) {
                        return Err(scopes.invalid(format!("undeclared security scheme `{scheme}`")));
                    }
                    Ok(SchemeUse {
                        scheme: scheme.to_owned(),
                        scopes: scopes
                            .items()?
                            .iter()
                            .map(|scope| scope.string().map(str::to_owned))
                            .collect::<Result<_>>()?,
                    })
                })
                .collect::<Result<_>>()?;
            Ok(SecurityRequirement { schemes: uses })
        })
        .collect::<Result<_>>()?;
    Ok(Some(alternatives))
}

impl<'a> Frontend<'a> {
    pub(super) fn security_scheme(&mut self, resolved: &Resolved<'a>) -> Result<SecurityScheme> {
        let at = &resolved.at;
        self.schemas.report_keys_except(
            at,
            &[&[
                "type",
                "description",
                "name",
                "in",
                "scheme",
                "bearerFormat",
                "flows",
                "openIdConnectUrl",
            ]],
            "security scheme key",
        );
        let kind = match at.required_string("type")?.as_str() {
            "http" => http_scheme(at)?,
            "apiKey" => SecuritySchemeKind::ApiKey {
                location: api_key_location(&at.required("in")?)?,
                name: at.required_string("name")?,
            },
            "oauth2" => SecuritySchemeKind::OAuth2 {
                flows: at
                    .required("flows")?
                    .entries()?
                    .into_iter()
                    .filter(|(name, _)| !name.starts_with("x-"))
                    .map(|(name, flow)| self.oauth_flow(name, &flow))
                    .collect::<Result<_>>()?,
            },
            "openIdConnect" => SecuritySchemeKind::OpenIdConnect {
                url: at.required_string("openIdConnectUrl")?,
            },
            "mutualTLS" => SecuritySchemeKind::MutualTls,
            other => return Err(at.invalid(format!("unknown security scheme type `{other}`"))),
        };
        Ok(SecurityScheme {
            kind,
            description: resolved.description()?,
        })
    }

    fn oauth_flow(&mut self, name: &str, at: &At<'a>) -> Result<OAuthFlow> {
        self.schemas.report_keys_except(
            at,
            &[&["authorizationUrl", "tokenUrl", "refreshUrl", "scopes"]],
            "OAuth2 flow key",
        );
        Ok(OAuthFlow {
            name: name.to_owned(),
            authorization_url: at.opt_string("authorizationUrl")?,
            token_url: at.opt_string("tokenUrl")?,
            refresh_url: at.opt_string("refreshUrl")?,
            scopes: at
                .required("scopes")?
                .entries()?
                .into_iter()
                .map(|(scope, _)| scope.to_owned())
                .collect(),
        })
    }
}

pub(in crate::frontend) fn http_scheme(at: &At<'_>) -> Result<SecuritySchemeKind> {
    // The names of HTTP authentication schemes are case-insensitive.
    let scheme = at.required_string("scheme")?.to_ascii_lowercase();
    Ok(match scheme.as_str() {
        "bearer" => SecuritySchemeKind::HttpBearer {
            format: at.opt_string("bearerFormat")?,
        },
        "basic" => SecuritySchemeKind::HttpBasic,
        _ => SecuritySchemeKind::HttpOther { scheme },
    })
}

pub(in crate::frontend) fn api_key_location(at: &At<'_>) -> Result<ApiKeyLocation> {
    match at.string()? {
        "header" => Ok(ApiKeyLocation::Header),
        "query" => Ok(ApiKeyLocation::Query),
        "cookie" => Ok(ApiKeyLocation::Cookie),
        other => Err(at.invalid(format!("unknown API key location `{other}`"))),
    }
}
