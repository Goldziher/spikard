//! The routes of the `App` service, for the server templates of Go and C#.

use alef::core::ir::{ServiceDef, TypeRef};
use anyhow::{Context as _, Result, ensure};
use heck::ToUpperCamelCase as _;
use minijinja::{Value, context};

/// The verb shortcuts of `App::route` as template values with the keys `name`, `method` and `verb`.
///
/// # Errors
///
/// Returns an error if the services differ from what the templates wrap, so that a new registration
/// or configurator cannot be left out of a binding unnoticed.
pub fn template_values(services: &[ServiceDef]) -> Result<Vec<Value>> {
    let [service] = services else {
        anyhow::bail!("the server templates wrap one service, found {}", services.len());
    };
    let registrations: Vec<_> = service.registrations.iter().map(|item| item.method.as_str()).collect();
    let configurators: Vec<_> = service.configurators.iter().map(|item| item.name.as_str()).collect();
    ensure!(
        service.name == "App" && registrations == ["route"] && configurators == ["config"],
        "the server templates wrap App with the registration `route` and the configurator `config`, found {} \
         with {registrations:?} and {configurators:?}; update templates/go/server.go.jinja and \
         templates/csharp/AppService.cs.jinja",
        service.name
    );
    let route = service.registrations.first().context("App has no registration")?;
    route
        .variants
        .iter()
        .map(|variant| {
            ensure!(
                matches!(variant.signature_params.as_slice(), [param] if param.ty == TypeRef::String),
                "the server templates pass only a path to App.{}, but its signature differs",
                variant.name
            );
            Ok(context! {
                name => &variant.name,
                method => variant.name.to_upper_camel_case(),
                verb => variant.name.to_uppercase(),
            })
        })
        .collect()
}

#[cfg(test)]
pub mod test_support {
    use alef::core::ir::{ApiSurface, MethodDef, ParamDef, RegistrationDef, RegistrationVariant, ServiceDef, TypeRef};

    #[must_use]
    pub fn named(name: &str) -> MethodDef {
        MethodDef {
            name: name.to_owned(),
            ..MethodDef::default()
        }
    }

    #[must_use]
    pub fn param(name: &str) -> ParamDef {
        ParamDef {
            name: name.to_owned(),
            ty: TypeRef::String,
            ..ParamDef::default()
        }
    }

    /// An API surface with the `App` service and a path route per verb.
    #[must_use]
    pub fn surface(verbs: &[&str]) -> ApiSurface {
        ApiSurface {
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: named("new"),
                configurators: vec![named("config")],
                registrations: vec![RegistrationDef {
                    method: "route".to_owned(),
                    variants: verbs
                        .iter()
                        .map(|&verb| RegistrationVariant {
                            name: verb.to_owned(),
                            signature_params: vec![param("path")],
                            ..RegistrationVariant::default()
                        })
                        .collect(),
                    ..RegistrationDef::default()
                }],
                entrypoints: Vec::new(),
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::template_values;
    use super::test_support::{named, param, surface};
    use alef::core::ir::RegistrationDef;

    #[test]
    fn an_unknown_service_shape_is_an_error() {
        assert_eq!(template_values(&surface(&["get", "post"]).services).unwrap().len(), 2);

        let mut configurator = surface(&["get"]);
        configurator.services[0].configurators.push(named("limits"));
        let mut registration = surface(&["get"]);
        registration.services[0].registrations.push(RegistrationDef {
            method: "websocket".to_owned(),
            ..RegistrationDef::default()
        });
        let mut signature = surface(&["get"]);
        signature.services[0].registrations[0].variants[0]
            .signature_params
            .push(param("summary"));
        let mut service = surface(&["get"]);
        service.services.extend(surface(&["get"]).services);

        for (name, api) in [
            ("configurator", configurator),
            ("registration", registration),
            ("signature", signature),
            ("service", service),
        ] {
            assert!(template_values(&api.services).is_err(), "{name}");
        }
    }
}
