//! Security schemes and requirements.
//!
//! Anything malformed here is an error, never a diagnostic: a requirement that is left out would
//! generate an unprotected route.

use super::Frontend;
use crate::error::Result;
use crate::frontend::document::{At, unescape_token};
use crate::frontend::naming::pascal;
use crate::frontend::openapi::security::{api_key_location, http_scheme};
use crate::ir::{OAuthFlow, SchemeUse, SecurityRequirement, SecurityScheme, SecuritySchemeKind};

const SCHEMES: &str = "/components/securitySchemes/";

impl<'a> Frontend<'a> {
    pub(super) fn declare_security_schemes(&mut self) -> Result<()> {
        let Some(components) = self.root.get("components") else {
            return Ok(());
        };
        let schemes = components.entries_of("securitySchemes")?;
        for (name, _) in &schemes {
            self.scheme_names.reserve(name);
        }
        for (name, entry) in schemes {
            // An external scheme stays undeclared; a requirement that uses it is an error.
            if let Some(resolved) = self.resolve(&entry)? {
                let scheme = self.security_scheme(&resolved.at)?;
                self.security_schemes.insert(name.to_owned(), scheme);
            }
        }
        Ok(())
    }

    /// The alternatives in a `security` list, whose entries are schemes or references to them.
    pub(super) fn requirements(&mut self, list: Option<At<'a>>) -> Result<Vec<SecurityRequirement>> {
        let Some(list) = list else {
            return Ok(Vec::new());
        };
        list.items()?
            .iter()
            .map(|entry| {
                let at = self.resolve_required(entry, "a security scheme")?.at;
                Ok(SecurityRequirement {
                    schemes: vec![SchemeUse {
                        scheme: self.scheme_name(&at)?,
                        scopes: at.strings_of("scopes")?,
                    }],
                })
            })
            .collect()
    }

    /// The key of a scheme in the representation. One that is written in place is added there.
    fn scheme_name(&mut self, at: &At<'a>) -> Result<String> {
        let component = at.pointer.strip_prefix(SCHEMES).map(unescape_token);
        if let Some(name) = component.filter(|name| self.security_schemes.contains_key(name)) {
            return Ok(name);
        }
        let scheme = self.security_scheme(at)?;
        let known = self.security_schemes.iter().find(|(_, known)| **known == scheme);
        if let Some((name, _)) = known {
            return Ok(name.clone());
        }
        let name = self.scheme_names.claim(&pascal(&at.required_string("type")?));
        self.security_schemes.insert(name.clone(), scheme);
        Ok(name)
    }

    fn security_scheme(&mut self, at: &At<'a>) -> Result<SecurityScheme> {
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
                "scopes",
            ]],
            "security scheme key",
        );
        let declared = at.required_string("type")?;
        let kind = match declared.as_str() {
            "http" => http_scheme(at)?,
            "httpApiKey" => SecuritySchemeKind::ApiKey {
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
            "X509" => SecuritySchemeKind::MutualTls,
            // `apiKey` is a key in the user name or password of the protocol, not in a header.
            "userPassword"
            | "apiKey"
            | "symmetricEncryption"
            | "asymmetricEncryption"
            | "plain"
            | "scramSha256"
            | "scramSha512"
            | "gssapi" => SecuritySchemeKind::Other { name: declared },
            other => return Err(at.invalid(format!("unknown security scheme type `{other}`"))),
        };
        Ok(SecurityScheme {
            kind,
            description: at.opt_string("description")?,
        })
    }

    fn oauth_flow(&mut self, name: &str, at: &At<'a>) -> Result<OAuthFlow> {
        self.schemas.report_keys_except(
            at,
            &[&["authorizationUrl", "tokenUrl", "refreshUrl", "availableScopes"]],
            "OAuth2 flow key",
        );
        Ok(OAuthFlow {
            name: name.to_owned(),
            authorization_url: at.opt_string("authorizationUrl")?,
            token_url: at.opt_string("tokenUrl")?,
            refresh_url: at.opt_string("refreshUrl")?,
            scopes: at
                .required("availableScopes")?
                .entries()?
                .into_iter()
                .map(|(scope, _)| scope.to_owned())
                .collect(),
        })
    }
}
