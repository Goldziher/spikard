//! The low-level Go server API: `packages/go/server.go` and `packages/go/request.go`.
//!
//! alef writes the Go service wrapper to `service.go` in a stage that calls no extension hook, and
//! that wrapper deadlocks on shutdown, leaks a C string per route and keeps an integer in an
//! `unsafe.Pointer`. This module emits `App` and `Server` in `server.go` instead. A hand-owned
//! `service.go` without declarations takes the place of alef's file; `[workspace.ownership]` in
//! `alef.toml` lists it, so alef does not write it.
//!
//! `server.go` holds everything that touches the C ABI, and relies on this contract:
//!
//! - `spikard_app_register_route(owner, builder, handler, context, destroy)` and
//!   `spikard_app_<verb>(owner, path, handler, context, destroy)` register a route. The library calls
//!   `destroy(context)` when it drops the route, and possibly when the registration fails.
//! - `handler(context, const SPIKARDRequestView *, uint64_t token)` starts one request. The view stays
//!   valid until the token is answered. Its fields are `method`, `path`, `query`, `route`, `headers`,
//!   `headers_len`, `path_params`, `path_params_len`, `validated_params_json`, `body`, `request_id` and
//!   `body_json`. A text or byte field is an `SPIKARDSlice` (`data`, `len`), and a header or parameter
//!   an `SPIKARDHeader` (`name`, `value`). `body_json` is the body as JSON: the bytes of a JSON body,
//!   and the fields the core parsed from a form or a multipart body.
//! - `spikard_respond(token, const SPIKARDResponseView *)` answers from any thread. The view has
//!   `struct_size`, `status`, `body_kind` (0 none, 1 JSON, 2 bytes, 3 text), `headers`, `headers_len` and
//!   `body`. A code other than 0 means that the token still needs an answer, unless it had one.
//! - `spikard_respond_error(token, type_name, message)` answers with a 500 problem that has neither.
//! - `spikard_request_on_cancel(token, callback, context)` runs the callback once if the request ends
//!   before it is answered, or at once if it has ended.
//! - `spikard_app_start(owner)` binds the address and returns a server handle, or 0 with the last
//!   error set. `spikard_app_ep_run(owner, cancel_token)` blocks, and returns 0 when the token was
//!   cancelled and the server shut down. Both use up `owner`, also when they fail.
//! - `spikard_server_stop(server, timeout_ms)` returns 0 once the server has stopped and dropped its
//!   handlers, and another code if the timeout ends first. A timeout of 0 is the configured one.
//! - `spikard_server_local_addr(server, buffer, capacity, *needed)` writes `ip:port` and a NUL.
//! - `spikard_server_free(server)` frees the handle after a stop.

use crate::emit::problem;
use alef::core::backend::GeneratedFile;
use alef::core::ir::{ApiSurface, RegistrationVariant, ServiceDef, TypeRef};
use anyhow::{Context as _, Result, ensure};
use heck::ToUpperCamelCase as _;
use minijinja::{Environment, context, syntax::SyntaxConfig};
use std::path::PathBuf;

const SERVER_FILE: &str = "packages/go/server.go";
const REQUEST_FILE: &str = "packages/go/request.go";
const SERVER_TEMPLATE: &str = include_str!("../templates/go/server.go.jinja");
const REQUEST_TEMPLATE: &str = include_str!("../templates/go/request.go.jinja");

/// Emit `server.go` and `request.go` for the `App` service. Emits nothing for an API surface without
/// services.
///
/// # Errors
///
/// Returns an error if the services differ from what the template wraps, so that a new
/// registration or configurator cannot be left out of the Go binding unnoticed.
pub fn emit(api: &ApiSurface) -> Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(Vec::new());
    }
    let routes: Vec<_> = path_routes(&api.services)?
        .iter()
        .map(|variant| {
            context! {
                name => &variant.name,
                method => variant.name.to_upper_camel_case(),
                verb => variant.name.to_uppercase(),
            }
        })
        .collect();
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    let server = env.render_str(SERVER_TEMPLATE, context! { routes })?;
    let request = env.render_str(
        REQUEST_TEMPLATE,
        context! {
            problems => problem::template_values(),
            problem_content_type => problem::PROBLEM_CONTENT_TYPE,
        },
    )?;
    Ok([(SERVER_FILE, server), (REQUEST_FILE, request)]
        .map(|(path, content)| GeneratedFile {
            path: PathBuf::from(path),
            content,
            generated_header: true,
        })
        .into())
}

/// Return the per-method shortcuts of `App::route`, each of which takes only a path.
fn path_routes(services: &[ServiceDef]) -> Result<&[RegistrationVariant]> {
    let [service] = services else {
        anyhow::bail!("server.go wraps one service, found {}", services.len());
    };
    let registrations: Vec<_> = service.registrations.iter().map(|item| item.method.as_str()).collect();
    let configurators: Vec<_> = service.configurators.iter().map(|item| item.name.as_str()).collect();
    ensure!(
        service.name == "App" && registrations == ["route"] && configurators == ["config"],
        "server.go wraps App with the registration `route` and the configurator `config`, found {} with \
         {registrations:?} and {configurators:?}; update templates/go/server.go.jinja",
        service.name
    );
    let route = service.registrations.first().context("App has no registration")?;
    for variant in &route.variants {
        ensure!(
            matches!(variant.signature_params.as_slice(), [param] if param.ty == TypeRef::String),
            "server.go passes only a path to App.{}, but its signature differs; update \
             templates/go/server.go.jinja",
            variant.name
        );
    }
    Ok(&route.variants)
}

#[cfg(test)]
mod tests {
    use super::emit;
    use alef::core::config::NewAlefConfig;
    use alef::core::ir::{ApiSurface, MethodDef, ParamDef, RegistrationDef, RegistrationVariant, ServiceDef, TypeRef};
    use std::path::Path;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const SERVICE_GO: &str = include_str!("../../../../packages/go/service.go");

    fn named(name: &str) -> MethodDef {
        MethodDef {
            name: name.to_owned(),
            ..MethodDef::default()
        }
    }

    fn param(name: &str) -> ParamDef {
        ParamDef {
            name: name.to_owned(),
            ty: TypeRef::String,
            ..ParamDef::default()
        }
    }

    fn surface(verbs: &[&str]) -> ApiSurface {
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

    fn rendered_file(verbs: &[&str], path: &str) -> String {
        let files = emit(&surface(verbs)).unwrap();
        assert_eq!(files.len(), 2);
        let file = files.into_iter().find(|file| file.path == Path::new(path)).unwrap();
        assert!(file.generated_header);
        file.content
    }

    fn rendered(verbs: &[&str]) -> String {
        rendered_file(verbs, "packages/go/server.go")
    }

    #[test]
    fn each_shortcut_binds_and_frees_its_path() {
        let content = rendered(&["get", "post"]);
        for (method, name) in [("Get", "get"), ("Post", "post")] {
            assert!(
                content.contains(&format!(
                    "func (s *App) {method}(path string, handler Handler) error {{\n\
                     \tcPath := C.CString(path)\n\
                     \tdefer C.free(unsafe.Pointer(cPath))\n"
                )),
                "{method}"
            );
            assert!(
                content.contains(&format!("\t\treturn C.spikard_go_app_{name}(owner, cPath, handler)\n")),
                "{method}"
            );
        }
        // Each path and the configuration JSON. ~keep
        assert_eq!(content.matches("C.CString(").count(), 3);
        assert_eq!(content.matches("C.free(unsafe.Pointer(").count(), 3);
    }

    #[test]
    fn no_integer_becomes_an_unsafe_pointer_in_go() {
        let content = rendered(&["get"]);
        for line in content.lines().filter(|line| line.contains("unsafe.Pointer(")) {
            assert!(line.contains("C.free(unsafe.Pointer("), "{line}");
        }
        assert!(content.contains("cgo.NewHandle("));
    }

    #[test]
    fn every_exported_callback_is_declared_for_c() {
        let content = rendered(&["get"]);
        let exported: Vec<_> = content
            .lines()
            .filter_map(|line| line.strip_prefix("//export "))
            .collect();
        assert_eq!(exported.len(), 3);
        for name in exported {
            assert!(content.contains(&format!("extern void {name}(uintptr_t ")), "{name}");
            assert!(content.contains(&format!("\nfunc {name}(")), "{name}");
        }
    }

    #[test]
    fn a_problem_has_the_registered_code_of_its_status() {
        let content = rendered_file(&["get"], "packages/go/request.go");
        assert!(content.contains(
            "\t404: {\"not_found\", \"https://goldziher.github.io/spikard/errors/not-found\", \"Resource Not Found\"},\n"
        ));
        assert!(content.contains("\"content-type\": \"application/problem+json; charset=utf-8\""));
        assert!(!content.contains("{{"), "a template tag is left");
    }

    #[test]
    fn a_running_server_does_not_hold_the_app_lock() {
        let content = rendered(&["get"]);
        for method in [
            "Start(ctx context.Context) (*Server, error)",
            "Run(ctx context.Context) error",
        ] {
            let start = content.find(&format!("func (s *App) {method} {{\n")).expect(method);
            let body = &content[start..start + content[start..].find("\n}\n").expect(method)];
            assert!(body.contains("s.take()"), "{method}");
            assert!(!body.contains("s.mu"), "{method}");
        }
        assert!(!content.contains("StartBackground"));
    }

    #[test]
    fn an_unknown_service_shape_is_an_error() {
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
            assert!(emit(&api).is_err(), "{name}");
        }
    }

    #[test]
    fn a_surface_without_services_emits_nothing() {
        assert!(emit(&ApiSurface::default()).unwrap().is_empty());
    }

    #[test]
    fn the_file_that_replaces_alefs_service_wrapper_is_hand_owned_and_empty() {
        let config: NewAlefConfig = toml::from_str(ALEF_TOML).unwrap();
        assert!(
            config
                .workspace
                .ownership
                .user_owned
                .iter()
                .any(|path| path == "packages/go/service.go")
        );
        let code: Vec<_> = SERVICE_GO
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with("//"))
            .collect();
        assert_eq!(code, ["package spikard"]);
    }
}
