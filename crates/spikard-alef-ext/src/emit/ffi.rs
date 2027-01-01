//! Rewrites of alef's C ABI crate, `crates/spikard-ffi`.

use super::rewrite::replace_exactly;
use super::service_api::{self, SERVICE_FILE};
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::{
    ApiSurface, EntrypointKind, RegistrationDef, RegistrationVariant, ServiceDef, TypeRef, WrapperConstructorArg,
};
use anyhow::{Context as _, Result, bail, ensure};
use minijinja::syntax::SyntaxConfig;
use minijinja::{Environment, UndefinedBehavior, Value, context};
use std::collections::BTreeSet;
use std::path::Path;

const LIB: &str = "crates/spikard-ffi/src/lib.rs";
const CBINDGEN: &str = "crates/spikard-ffi/cbindgen.toml";
const BUILD: &str = "crates/spikard-ffi/build.rs";
const MANIFEST: &str = "crates/spikard-ffi/Cargo.toml";
const SOURCES: &str = "crates/spikard-ffi/src";

/// The declaration of the service module, named after its file. cbindgen reads a `service.rs` before it
/// looks at a `#[path]` attribute, and the placeholder of that name holds no export.
const SERVICE_MODULE: &str = "pub mod service_configured;";

/// The attribute with which alef turns off the checks of unsafe code.
const UNCHECKED_UNSAFE: &str = "#![allow(unsafe_op_in_unsafe_fn, unsafe_attr_outside_unsafe)]\n";

/// The last variant of the error codes that every alef library has.
const LAST_BUILTIN_CODE: &str = "    SpikardErrorCodeInvalidJson = 7,\n";

/// The codes of `spikard_server_stop` and `spikard_server_wait`, which alef does not know. They come after
/// the built-in codes and stay below those of [`ERROR_CODES`].
const SERVER_CODES: &str = "    SpikardErrorCodeAlreadyStopped = 8,\n    SpikardErrorCodeDrainTimeout = 9,\n";

/// The replacement for [`UNCHECKED_UNSAFE`]. The style groups stay off: alef renders the same code for
/// every project and does not follow them.
const CHECKED_UNSAFE: &str = "\
#![deny(
    unsafe_op_in_unsafe_fn,
    clippy::not_unsafe_ptr_arg_deref,
    clippy::undocumented_unsafe_blocks
)]
#![allow(clippy::pedantic, clippy::nursery)]
";

/// The first item of the build script, which is a crate of its own and needs its own attribute.
const BUILD_START: &str = "use std::ffi::OsString;\n";
const BUILD_START_WITH_LINTS: &str = "#![allow(clippy::pedantic, clippy::nursery)]\n\nuse std::ffi::OsString;\n";

/// The dependencies of the manifest, and the same ones with the HTTP types that the service glue names.
const DEPENDENCIES: &str = "[dependencies]\nserde = \"1\"\n";
const DEPENDENCIES_WITH_HTTP: &str = "[dependencies]\nhttp = \"1\"\nserde = \"1\"\n";

/// The lint tables alef writes in place of the lints of the workspace.
const LOCAL_LINTS: &str = "\
# This crate deliberately does not use `[lints]` / `workspace = true`: its C-ABI /
# PyO3 / napi / ext-php-rs / NIF boundary requires `unsafe` code. Local lint tables
# avoid inheriting workspace policies that could reject these boundaries, and select
# the lints this binding can actually satisfy. ~keep
[lints.clippy]
dbg_macro = \"deny\"
print_stderr = \"deny\"
print_stdout = \"deny\"

[lints.cargo]
unused_dependencies = \"allow\"
";

const WORKSPACE_LINTS: &str = "[lints]\nworkspace = true\n";

/// The prefix cbindgen gives every exported type name.
const TYPE_PREFIX: &str = "SPIKARD";

/// The constant that [`RUNTIME_COMMENT`] documents. alef writes both only for an API with async calls.
const RUNTIME_CONSTANT: &str = "const FFI_RUNTIME_STACK_SIZE_BYTES: usize";

/// alef's reason for the worker stack size, which names features of another project.
const RUNTIME_COMMENT: &str = "\
default worker stack can overflow on a deep extraction
// future (a nested archive member, a multi-stage OCR pipeline), and a stack overflow
// aborts the process with SIGBUS instead of raising a catchable panic.
";

const NEUTRAL_RUNTIME_COMMENT: &str = "\
default worker stack can overflow on a deeply nested
// future, and a stack overflow aborts the process with SIGBUS instead of raising a
// catchable panic.
";

/// The service glue. It replaces the one alef renders, which drops the reason of most failures and
/// never tells the host when a handler context is unused.
const SERVICE_TEMPLATE: &str = include_str!("../templates/ffi/service.rs.jinja");

/// The end of a line in the error mapping that gives a variant no code of its own.
const UNKNOWN_ERROR_ARM: &str = " => ALEF_FFI_UNKNOWN_ERROR,";

/// The error code of each variant of the errors that cross the C ABI, by error type.
///
/// The codes are part of the C ABI: add one for a new variant, and never change or reuse one. alef keeps
/// the codes below 100 for its own failures, such as an invalid handle or a panic. 103 was `AppError::GraphQL`.
const ERROR_CODES: &[(&str, &[(&str, u32)])] = &[
    ("AppError", &[("Route", 100), ("Server", 101), ("Decode", 102)]),
    (
        "GraphQLError",
        &[
            ("ExecutionError", 200),
            ("SchemaBuildError", 201),
            ("RequestHandlingError", 202),
            ("SerializationError", 203),
            ("JsonError", 204),
            ("ValidationError", 205),
            ("ParseError", 206),
            ("AuthenticationError", 207),
            ("AuthorizationError", 208),
            ("NotFound", 209),
            ("RateLimitExceeded", 210),
            ("InvalidInput", 211),
            ("ComplexityLimitExceeded", 212),
            ("DepthLimitExceeded", 213),
            ("IntrospectionDisabled", 214),
            ("InternalError", 215),
        ],
    ),
    (
        "SchemaError",
        &[
            ("BuildingFailed", 300),
            ("ValidationError", 301),
            ("ComplexityLimitExceeded", 302),
            ("DepthLimitExceeded", 303),
        ],
    ),
];

const DECLARATIONS_START: &str = "after_includes = \"\"\"\n/* Opaque type forward declarations */\n";
const DECLARATIONS_END: &str = "\n\"\"\"\n";

/// Mark the return type of each consuming service entrypoint as one that no C function can return.
///
/// `App::into_router` returns an `axum::Router`. alef resolves this foreign type to a string, so the
/// C ABI and the bindings on top of it export a function that consumes the app, drops the router and
/// answers a status code. alef skips a consuming entrypoint whose return type cannot cross the C ABI,
/// which is what [`TypeRef::Json`] states. The bindings that do not use the C ABI only ask whether
/// the entrypoint returns something, so they keep the method.
pub fn hide_consuming_entrypoints(api: &mut ApiSurface) {
    for entrypoint in api.services.iter_mut().flat_map(|service| &mut service.entrypoints) {
        if entrypoint.kind == EntrypointKind::Finalize {
            entrypoint.return_type = TypeRef::Json;
        }
    }
}

/// Give the variants of each error in [`ERROR_CODES`] their codes.
///
/// Without a code, alef reports every variant as an unknown error in the C ABI and in the bindings on
/// top of it. A code that the core sets with an attribute stays. [`transform`] rejects a variant that
/// has no code after this.
///
/// # Errors
///
/// Returns an error if [`ERROR_CODES`] names a variant that the error does not have.
pub fn assign_error_codes(api: &mut ApiSurface) -> Result<()> {
    for error in &mut api.errors {
        let Some((_, codes)) = ERROR_CODES.iter().find(|(name, _)| *name == error.name) else {
            continue;
        };
        for (name, code) in *codes {
            let variant = error
                .variants
                .iter_mut()
                .find(|variant| variant.name == *name)
                .with_context(|| format!("{}::{name} has error code {code} but does not exist", error.name))?;
            variant.error_code = variant.error_code.or(Some(*code));
        }
    }
    Ok(())
}

/// Rewrite the generated C ABI crate.
///
/// - Compile the service glue of this extension instead of the one alef renders.
/// - Give the failures of a server handle their own error codes.
/// - Add the `http` dependency of the service glue.
/// - Turn on the lints for unsafe code.
/// - Drop the forward declarations no exported function uses.
/// - Describe the runtime stack size without naming another project's features.
///
/// # Errors
///
/// Returns an error if alef output has a form a rewrite does not recognize, or if the service is not
/// the one [`SERVICE_TEMPLATE`] is written for.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if !api.services.is_empty() {
        service_api::take_over(api, Language::Ffi, files)?;
        let service = Path::new(SOURCES).join(SERVICE_FILE);
        let file = files
            .iter_mut()
            .find(|file| file.path == service)
            .with_context(|| format!("{}: not among the generated files", service.display()))?;
        file.content = render_service(api)?;
        replace_exactly(files, Path::new(LIB), service_api::MODULE, SERVICE_MODULE, 1)?;
        add_server_codes(files)?;
        replace_exactly(files, Path::new(MANIFEST), DEPENDENCIES, DEPENDENCIES_WITH_HTTP, 1)?;
    }
    require_error_codes(files)?;
    check_unsafe_code(files)?;
    neutralize_runtime_comment(files)?;
    let pointees = pointee_types(files);
    let config = files
        .iter_mut()
        .find(|file| file.path == Path::new(CBINDGEN))
        .with_context(|| format!("{CBINDGEN}: not among the generated files"))?;
    config.content = drop_unused_declarations(&config.content, &pointees)?;
    Ok(())
}

/// Declare [`SERVER_CODES`] in the error code enum, from which cbindgen writes the constants of the header.
fn add_server_codes(files: &mut [GeneratedFile]) -> Result<()> {
    let codes = format!("{LAST_BUILTIN_CODE}{SERVER_CODES}");
    replace_exactly(files, Path::new(LIB), LAST_BUILTIN_CODE, &codes, 1)
}

/// Make the C ABI crate use the lints of the workspace.
///
/// # Errors
///
/// Returns an error if alef writes other lint tables.
pub fn use_workspace_lints(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(files, Path::new(MANIFEST), LOCAL_LINTS, WORKSPACE_LINTS, 1)
}

fn check_unsafe_code(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(files, Path::new(LIB), UNCHECKED_UNSAFE, CHECKED_UNSAFE, 1)?;
    replace_exactly(files, Path::new(BUILD), BUILD_START, BUILD_START_WITH_LINTS, 1)
}

/// Fail when the mapping in `lib.rs` reports a named variant as an unknown error.
fn require_error_codes(files: &[GeneratedFile]) -> Result<()> {
    let library = files
        .iter()
        .find(|file| file.path == Path::new(LIB))
        .with_context(|| format!("{LIB}: not among the generated files"))?;
    let missing: Vec<_> = library
        .content
        .lines()
        .filter_map(|line| line.trim().strip_suffix(UNKNOWN_ERROR_ARM))
        .filter(|pattern| *pattern != "_")
        .collect();
    ensure!(
        missing.is_empty(),
        "no error code for {}; add new ones to ERROR_CODES in emit/ffi.rs",
        missing.join(", ")
    );
    Ok(())
}

/// Render [`SERVICE_TEMPLATE`] for the service of `api`.
fn render_service(api: &ApiSurface) -> Result<String> {
    let [service] = api.services.as_slice() else {
        bail!("the C ABI has glue for one service, found {}", api.services.len());
    };
    let [registration] = service.registrations.as_slice() else {
        bail!(
            "{}: the C ABI has glue for one registration, found {}",
            service.name,
            service.registrations.len()
        );
    };
    let contract = api
        .handler_contracts
        .iter()
        .find(|contract| contract.trait_name == registration.callback_contract)
        .with_context(|| format!("no handler contract {}", registration.callback_contract))?;
    check_service(service, registration)?;
    let routes = registration.variants.iter().map(route).collect::<Result<Vec<_>>>()?;
    let mut environment = Environment::new();
    environment.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    environment.set_undefined_behavior(UndefinedBehavior::Strict);
    environment.add_template("service.rs.jinja", SERVICE_TEMPLATE)?;
    let rendered = environment.get_template("service.rs.jinja")?.render(context! {
        app => &service.rust_path,
        contract => &contract.rust_path,
        register_method => &registration.method,
        routes,
    })?;
    Ok(rendered)
}

/// Fail when the service has a method that the template does not export, or lacks one that it does.
fn check_service(service: &ServiceDef, registration: &RegistrationDef) -> Result<()> {
    ensure!(service.name == "App", "the C ABI has no glue for {}", service.name);
    let parameters: Vec<_> = registration.metadata_params.iter().map(|param| &param.ty).collect();
    ensure!(
        parameters == [&TypeRef::Named("RouteBuilder".to_owned())],
        "App::{}: the C ABI passes one RouteBuilder, found {parameters:?}",
        registration.method
    );
    let configurators: Vec<_> = service
        .configurators
        .iter()
        .map(|method| method.name.as_str())
        .collect();
    ensure!(
        configurators == ["config"],
        "App: the C ABI exports the configurator `config`, found {configurators:?}"
    );
    let run: Vec<_> = service
        .entrypoints
        .iter()
        .filter(|entrypoint| entrypoint.kind == EntrypointKind::Run)
        .map(|entrypoint| entrypoint.method.as_str())
        .collect();
    ensure!(
        run == ["run"],
        "App: the C ABI exports the entrypoint `run`, found {run:?}"
    );
    Ok(())
}

/// The template values of a registration that fixes the method and takes the path.
fn route(variant: &RegistrationVariant) -> Result<Value> {
    let call = variant
        .wrapper_call
        .as_ref()
        .with_context(|| format!("App::{}: no constructor call", variant.name))?;
    let [
        WrapperConstructorArg::Fixed { value_expr, .. },
        WrapperConstructorArg::Free { param },
    ] = call.args.as_slice()
    else {
        bail!("App::{}: expected a fixed method and a path", variant.name);
    };
    ensure!(
        param.name == "path" && param.ty == TypeRef::String,
        "App::{}: expected a path, found {}",
        variant.name,
        param.name
    );
    let doc = variant
        .doc
        .as_deref()
        .with_context(|| format!("App::{}: no description", variant.name))?;
    Ok(context! { name => &variant.name, method => value_expr, doc })
}

fn neutralize_runtime_comment(files: &mut [GeneratedFile]) -> Result<()> {
    let count = files
        .iter()
        .filter(|file| file.path == Path::new(LIB))
        .map(|file| file.content.matches(RUNTIME_CONSTANT).count())
        .sum();
    replace_exactly(files, Path::new(LIB), RUNTIME_COMMENT, NEUTRAL_RUNTIME_COMMENT, count)
}

/// The last path segment of every type that the exported code uses behind a raw pointer.
fn pointee_types(files: &[GeneratedFile]) -> BTreeSet<String> {
    files
        .iter()
        .filter(|file| file.path.starts_with(SOURCES))
        .flat_map(|file| ["*const ", "*mut "].map(|pointer| file.content.split(pointer).skip(1)))
        .flatten()
        .filter_map(|rest| {
            rest.split(|c: char| !c.is_alphanumeric() && c != '_' && c != ':')
                .next()?
                .rsplit(':')
                .next()
        })
        .map(str::to_owned)
        .collect()
}

/// Remove the `typedef struct` declarations of types that no pointer in the C ABI points to.
///
/// alef declares every type of the API. Values cross the C ABI as integer handles, so most of these
/// structs appear in no signature. The `typedef uint64_t` declarations stay, because the Go binding
/// names them.
///
/// # Errors
///
/// Returns an error if the configuration holds no block of forward declarations or a declaration has
/// an unknown form.
fn drop_unused_declarations(config: &str, pointees: &BTreeSet<String>) -> Result<String> {
    let (before, rest) = config
        .split_once(DECLARATIONS_START)
        .with_context(|| format!("{CBINDGEN}: no forward declarations"))?;
    let (declarations, after) = rest
        .split_once(DECLARATIONS_END)
        .with_context(|| format!("{CBINDGEN}: the forward declarations do not end"))?;

    let mut kept = String::new();
    let mut entry = String::new();
    let mut in_comment = false;
    for line in declarations.lines() {
        entry.push_str(line);
        entry.push('\n');
        in_comment = (in_comment || line.starts_with("/*")) && !line.trim_end().ends_with("*/");
        if in_comment || line.trim_end().ends_with("*/") {
            continue;
        }
        if is_used(line, pointees)? {
            kept.push_str(&entry);
        }
        entry.clear();
    }
    ensure!(
        entry.is_empty(),
        "{CBINDGEN}: a comment without a declaration: {entry:?}"
    );
    if kept.is_empty() {
        return Ok(format!("{before}{after}"));
    }
    Ok(format!(
        "{before}{DECLARATIONS_START}{}{DECLARATIONS_END}{after}",
        kept.trim_end()
    ))
}

fn is_used(declaration: &str, pointees: &BTreeSet<String>) -> Result<bool> {
    if declaration.starts_with("typedef uint64_t ") {
        return Ok(true);
    }
    let name = declaration
        .strip_prefix("typedef struct ")
        .and_then(|names| names.strip_suffix(';'))
        .and_then(|names| names.split_once(' '))
        .filter(|(tag, alias)| tag == alias)
        .and_then(|(tag, _)| tag.strip_prefix(TYPE_PREFIX))
        .with_context(|| format!("{CBINDGEN}: unknown forward declaration {declaration:?}"))?;
    Ok(pointees.contains(name))
}

#[cfg(test)]
mod tests {
    use super::{
        BUILD, CBINDGEN, ERROR_CODES, LAST_BUILTIN_CODE, LIB, LOCAL_LINTS, MANIFEST, NEUTRAL_RUNTIME_COMMENT,
        RUNTIME_COMMENT, RUNTIME_CONSTANT, SERVER_CODES, UNCHECKED_UNSAFE, add_server_codes, assign_error_codes,
        check_unsafe_code, drop_unused_declarations, hide_consuming_entrypoints, neutralize_runtime_comment,
        pointee_types, render_service, require_error_codes, use_workspace_lints,
    };
    use crate::emit::service_api::crate_config;
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{
        ApiSurface, EntrypointDef, EntrypointKind, ErrorDef, ErrorVariant, HandlerContractDef, MethodDef, ParamDef,
        RegistrationDef, RegistrationVariant, ServiceDef, TypeDef, TypeRef, VersionAnnotation, WrapperConstructorArg,
        WrapperConstructorCall,
    };
    use std::collections::BTreeSet;
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    fn param(name: &str, ty: TypeRef) -> ParamDef {
        ParamDef {
            name: name.to_owned(),
            ty,
            ..ParamDef::default()
        }
    }

    fn entrypoint(method: &str, kind: EntrypointKind, return_type: TypeRef) -> EntrypointDef {
        EntrypointDef {
            method: method.to_owned(),
            kind,
            is_async: kind == EntrypointKind::Run,
            params: Vec::new(),
            return_type,
            error_type: Some("AppError".to_owned()),
            doc: String::new(),
        }
    }

    fn route_registration() -> RegistrationDef {
        let path = param("path", TypeRef::String);
        RegistrationDef {
            method: "route".to_owned(),
            callback_param: "handler".to_owned(),
            callback_contract: "Handler".to_owned(),
            metadata_params: vec![param("builder", TypeRef::Named("RouteBuilder".to_owned()))],
            error_type: Some("AppError".to_owned()),
            variants: vec![RegistrationVariant {
                name: "get".to_owned(),
                wrapper_call: Some(WrapperConstructorCall {
                    metadata_param: "builder".to_owned(),
                    wrapper_type_path: "spikard::RouteBuilder".to_owned(),
                    wrapper_type_name: "RouteBuilder".to_owned(),
                    constructor_method: "new".to_owned(),
                    args: vec![
                        WrapperConstructorArg::Fixed {
                            param_name: "method".to_owned(),
                            value_expr: "spikard::Method::Get".to_owned(),
                        },
                        WrapperConstructorArg::Free { param: path.clone() },
                    ],
                    options: Vec::new(),
                }),
                signature_params: vec![path],
                doc: Some("Register a GET route at the given path.".to_owned()),
                ..RegistrationVariant::default()
            }],
            ..RegistrationDef::default()
        }
    }

    /// The parts of the real API surface that the service glue reads.
    fn surface() -> ApiSurface {
        ApiSurface {
            crate_name: "spikard".to_owned(),
            types: vec![TypeDef {
                name: "RouteBuilder".to_owned(),
                rust_path: "spikard::RouteBuilder".to_owned(),
                is_opaque: true,
                is_clone: true,
                ..TypeDef::default()
            }],
            handler_contracts: vec![HandlerContractDef {
                trait_name: "Handler".to_owned(),
                rust_path: "spikard::Handler".to_owned(),
                dispatch: MethodDef {
                    name: "call".to_owned(),
                    is_async: true,
                    ..MethodDef::default()
                },
                optional_methods: Vec::new(),
                wire_request_type: Some("RequestData".to_owned()),
                wire_response_type: Some("Response".to_owned()),
                dispatch_extra_params: Vec::new(),
                wire_param_name: None,
                dispatch_return_type: None,
                response_adapter: None,
                doc: String::new(),
            }],
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: MethodDef {
                    name: "new".to_owned(),
                    is_static: true,
                    ..MethodDef::default()
                },
                configurators: Vec::new(),
                registrations: vec![route_registration()],
                entrypoints: vec![
                    entrypoint("run", EntrypointKind::Run, TypeRef::Unit),
                    entrypoint("into_router", EntrypointKind::Finalize, TypeRef::String),
                ],
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    fn render_all(api: &ApiSurface, language: Language) -> String {
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let files = try_get_backend(language)
            .unwrap()
            .generate_service_api(api, &config)
            .unwrap();
        assert!(!files.is_empty(), "{language}: no service files");
        files
            .into_iter()
            .map(|file| file.content.to_lowercase().replace('_', ""))
            .collect()
    }

    #[test]
    fn the_c_abi_bindings_drop_the_router_entrypoint_and_the_others_keep_it() {
        let plain = surface();
        let mut hidden = surface();
        hide_consuming_entrypoints(&mut hidden);

        for language in [Language::Ffi, Language::Csharp, Language::Zig] {
            assert!(render_all(&plain, language).contains("intorouter"), "{language}");
            let rendered = render_all(&hidden, language);
            assert!(!rendered.contains("intorouter"), "{language}");
            assert!(rendered.contains("run"), "{language}");
        }
        for language in [Language::Python, Language::Node, Language::Ruby] {
            assert!(render_all(&hidden, language).contains("intorouter"), "{language}");
        }
    }

    /// [`surface`] with the configurator that the template exports.
    fn service_surface() -> ApiSurface {
        let mut api = surface();
        api.services[0].configurators.push(MethodDef {
            name: "config".to_owned(),
            ..MethodDef::default()
        });
        api
    }

    /// The exported functions of a rendered service, from the attribute to the end of the parameters.
    fn exports(service: &str) -> Vec<&str> {
        service
            .split("#[unsafe(no_mangle)]\n")
            .skip(1)
            .filter_map(|rest| rest.split_once(" {\n").map(|(signature, _)| signature))
            .collect()
    }

    #[test]
    fn every_registration_takes_the_context_destructor_after_the_context() {
        let service = render_service(&service_surface()).unwrap();
        let exports = exports(&service);
        assert_eq!(exports.len(), 16, "{exports:#?}");
        let registrations: Vec<_> = exports
            .iter()
            // ~keep `spikard_request_on_cancel` takes a callback too, but it registers no handler.
            .filter(|signature| signature.contains("fn spikard_app_") && signature.contains("callback:"))
            .collect();
        assert_eq!(registrations.len(), 2);
        for signature in registrations {
            assert!(
                signature.contains(
                    "    context: *mut c_void,\n    context_free: Option<unsafe extern \"C\" fn(context: *mut c_void)>,\n"
                ),
                "{signature}"
            );
        }
        assert_eq!(service.matches("/// `context_free` releases `context`").count(), 2);
        assert!(service.contains("spikard::RouteBuilder::new(spikard::Method::Get, path)"));
    }

    #[test]
    fn an_export_is_unsafe_exactly_when_it_takes_a_pointer() {
        let service = render_service(&service_surface()).unwrap();
        for signature in exports(&service) {
            // ~keep A function that only returns a pointer is safe to call.
            let params = signature.split(") ->").next().unwrap_or(signature);
            assert_eq!(
                signature.starts_with("pub unsafe extern"),
                ["*mut ", "*const ", ": Slice"].iter().any(|kind| params.contains(kind)),
                "{signature}"
            );
        }
    }

    #[test]
    fn the_failures_of_a_server_have_codes_of_their_own() {
        let mut files = [GeneratedFile {
            path: PathBuf::from(LIB),
            content: format!("enum AlefFfiErrorCode {{\n{LAST_BUILTIN_CODE}}}\n"),
            generated_header: true,
        }];
        add_server_codes(&mut files).unwrap();
        assert_eq!(
            files[0].content,
            format!("enum AlefFfiErrorCode {{\n{LAST_BUILTIN_CODE}{SERVER_CODES}}}\n")
        );

        let service = render_service(&service_surface()).unwrap();
        for name in ["SpikardErrorCodeAlreadyStopped", "SpikardErrorCodeDrainTimeout"] {
            assert!(SERVER_CODES.contains(name), "{name} is not declared");
            assert!(
                service.contains(&format!("AlefFfiErrorCode::{name} as i32;")),
                "{name} is not used"
            );
        }
    }

    #[test]
    fn the_service_returns_no_numeric_literal() {
        let service = render_service(&service_surface()).unwrap();
        for line in service.lines().map(str::trim) {
            let value = line.trim_start_matches("return ").rsplit("=> ").next().unwrap_or(line);
            assert!(value.trim_end_matches([';', ',']).parse::<i64>().is_err(), "{line:?}");
        }
        assert!(!service.contains("set_last_error(1") && !service.contains("set_last_error(2"));
        // ~keep The `BODY_` constants are the kinds of a response body and not codes.
        let constants = service
            .lines()
            .filter(|line| line.starts_with("const ") && !line.starts_with("const BODY_"));
        for line in constants {
            let numeric_code = line.contains(": i32 = ")
                && line
                    .trim_end_matches(';')
                    .rsplit("= ")
                    .next()
                    .is_some_and(|value| value.parse::<i32>().is_ok());
            assert!(!numeric_code, "{line:?}");
        }
    }

    #[test]
    fn a_service_the_template_does_not_cover_is_an_error() {
        type Change = fn(&mut ApiSurface);
        let changes: [(&str, Change); 6] = [
            ("one service", |api| api.services.clear()),
            ("one registration", |api| api.services[0].registrations.clear()),
            ("no handler contract", |api| api.handler_contracts.clear()),
            ("configurator", |api| api.services[0].configurators.clear()),
            ("entrypoint", |api| {
                api.services[0]
                    .entrypoints
                    .push(entrypoint("serve", EntrypointKind::Run, TypeRef::Unit));
            }),
            ("no constructor call", |api| {
                api.services[0].registrations[0].variants[0].wrapper_call = None;
            }),
        ];
        for (expected, change) in changes {
            let mut api = service_surface();
            change(&mut api);
            let error = render_service(&api).unwrap_err().to_string();
            assert!(error.contains(expected), "{expected:?} is not in {error:?}");
        }
    }

    fn error(name: &str, variants: &[&str]) -> ErrorDef {
        ErrorDef {
            name: name.to_owned(),
            rust_path: format!("spikard::{name}"),
            original_rust_path: String::new(),
            variants: variants
                .iter()
                .map(|variant| ErrorVariant {
                    name: (*variant).to_owned(),
                    ..ErrorVariant::default()
                })
                .collect(),
            doc: String::new(),
            methods: Vec::new(),
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: VersionAnnotation::default(),
            exception_base: None,
        }
    }

    #[test]
    fn the_error_codes_are_unique_and_leave_the_range_of_alef() {
        let codes: Vec<_> = ERROR_CODES
            .iter()
            .flat_map(|(_, codes)| codes.iter().map(|(_, code)| *code))
            .collect();
        assert_eq!(codes.iter().collect::<BTreeSet<_>>().len(), codes.len());
        assert!(codes.iter().all(|code| *code >= 100));
    }

    #[test]
    fn each_variant_gets_its_code_and_a_code_of_the_core_stays() {
        let mut api = surface();
        api.errors = vec![
            error("AppError", &["Route", "Server", "Decode"]),
            error("OtherError", &["Unlisted"]),
        ];
        api.errors[0].variants[1].error_code = Some(900);
        assign_error_codes(&mut api).unwrap();
        let codes = |index: usize| -> Vec<_> {
            api.errors[index]
                .variants
                .iter()
                .map(|variant| variant.error_code)
                .collect()
        };
        assert_eq!(codes(0), [Some(100), Some(900), Some(102)]);
        assert_eq!(codes(1), [None]);
    }

    #[test]
    fn a_code_for_a_missing_variant_is_an_error() {
        let mut api = surface();
        api.errors = vec![error("AppError", &["Route"])];
        let error = assign_error_codes(&mut api).unwrap_err();
        assert_eq!(
            error.to_string(),
            "AppError::Server has error code 101 but does not exist"
        );
    }

    #[test]
    fn a_variant_without_a_code_is_an_error() {
        let mapped = "            spikard::AppError::Route(..) => 100,\n            _ => ALEF_FFI_UNKNOWN_ERROR,\n";
        require_error_codes(&[file(LIB, mapped)]).unwrap();
        let unmapped = format!("{mapped}            spikard::AppError::New(..) => ALEF_FFI_UNKNOWN_ERROR,\n");
        let error = require_error_codes(&[file(LIB, &unmapped)]).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("no error code for spikard::AppError::New(..);")
        );
        assert!(require_error_codes(&[]).is_err());
    }

    #[test]
    fn the_crate_checks_unsafe_code_and_uses_the_workspace_lints() {
        let build = "// header\n\nuse std::ffi::OsString;\nuse std::io;\n";
        let mut files = vec![
            file(LIB, &format!("{UNCHECKED_UNSAFE}pub mod service;\n")),
            file(BUILD, build),
            file(MANIFEST, &format!("[dev-dependencies]\n\n{LOCAL_LINTS}")),
        ];
        check_unsafe_code(&mut files).unwrap();
        use_workspace_lints(&mut files).unwrap();
        assert!(files[0].content.starts_with("#![deny(\n    unsafe_op_in_unsafe_fn,\n"));
        assert!(!files[0].content.contains("allow(unsafe"));
        assert!(
            files[1]
                .content
                .contains("\n#![allow(clippy::pedantic, clippy::nursery)]\n\nuse std")
        );
        assert_eq!(files[2].content, "[dev-dependencies]\n\n[lints]\nworkspace = true\n");
        assert!(check_unsafe_code(&mut files).is_err());
        assert!(use_workspace_lints(&mut files).is_err());
    }

    #[test]
    fn every_unsafe_block_of_the_service_has_a_safety_comment() {
        let service = render_service(&service_surface()).unwrap();
        let mut examined = 0;
        let mut documented = false;
        for line in service.lines().map(str::trim) {
            if line.starts_with("// SAFETY:") {
                documented = true;
            } else if !line.starts_with("//") {
                if line.contains("unsafe { ") || line.starts_with("unsafe impl") {
                    examined += 1;
                    assert!(documented, "{line}");
                }
                documented = false;
            }
        }
        assert!(examined > 8, "examined {examined}");
    }

    #[test]
    fn the_runtime_comment_names_no_other_project() {
        let source = format!("// ~2 MB {RUNTIME_COMMENT}{RUNTIME_CONSTANT} = 1;\n");
        let mut files = vec![file(LIB, &source)];
        neutralize_runtime_comment(&mut files).unwrap();
        assert_eq!(
            files[0].content,
            format!("// ~2 MB {NEUTRAL_RUNTIME_COMMENT}{RUNTIME_CONSTANT} = 1;\n")
        );
    }

    #[test]
    fn a_changed_runtime_comment_is_an_error() {
        let mut files = vec![file(LIB, &format!("// other text\n{RUNTIME_CONSTANT} = 1;\n"))];
        assert!(neutralize_runtime_comment(&mut files).is_err());
    }

    #[test]
    fn a_library_without_a_runtime_is_unchanged() {
        let mut files = vec![file(LIB, "pub mod service;\n")];
        neutralize_runtime_comment(&mut files).unwrap();
        assert_eq!(files[0].content, "pub mod service;\n");
    }

    #[test]
    fn pointees_are_read_from_the_sources_of_the_c_abi_crate_only() {
        let files = vec![
            file(
                LIB,
                "fn f(e: *const graphql::GraphQLError, out: *mut usize) -> *mut c_char",
            ),
            file(CBINDGEN, "*const Ignored"),
        ];
        let expected = ["GraphQLError", "c_char", "usize"].map(str::to_owned);
        assert_eq!(pointee_types(&files), BTreeSet::from(expected));
    }

    #[test]
    fn only_used_declarations_and_handles_stay() {
        let config = "style = \"both\"\nafter_includes = \"\"\"\n/* Opaque type forward declarations */\n\
                      /**\n * An app; see `Other`.\n */\ntypedef struct SPIKARDApp SPIKARDApp;\n\
                      /**\n * A failure.\n */\ntypedef struct SPIKARDGraphQLError SPIKARDGraphQLError;\n\
                      typedef struct SPIKARDMethod SPIKARDMethod;\n\
                      /** One line. */\ntypedef uint64_t SPIKARDRouteBuilder;\n\"\"\"\n[defines]\n";
        let pointees = BTreeSet::from(["GraphQLError".to_owned()]);
        assert_eq!(
            drop_unused_declarations(config, &pointees).unwrap(),
            "style = \"both\"\nafter_includes = \"\"\"\n/* Opaque type forward declarations */\n\
             /**\n * A failure.\n */\ntypedef struct SPIKARDGraphQLError SPIKARDGraphQLError;\n\
             /** One line. */\ntypedef uint64_t SPIKARDRouteBuilder;\n\"\"\"\n[defines]\n"
        );
    }

    #[test]
    fn an_unknown_declaration_block_is_an_error() {
        let start = "after_includes = \"\"\"\n/* Opaque type forward declarations */\n";
        for config in [
            "[defines]\n".to_owned(),
            format!("{start}typedef struct SPIKARDApp SPIKARDApp;\n"),
            format!("{start}typedef struct SPIKARDApp SPIKARDOther;\n\"\"\"\n"),
            format!("{start}struct SPIKARDApp;\n\"\"\"\n"),
            format!("{start}/** A comment. */\n\"\"\"\n"),
        ] {
            assert!(
                drop_unused_declarations(&config, &BTreeSet::new()).is_err(),
                "{config:?}"
            );
        }
    }

    #[test]
    fn the_file_that_replaces_alefs_service_glue_is_hand_owned_and_empty() {
        let config: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let owned = config["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        assert!(
            owned
                .iter()
                .any(|entry| entry.as_str() == Some("crates/spikard-ffi/src/service.rs"))
        );
        let placeholder = include_str!("../../../spikard-ffi/src/service.rs");
        assert!(
            placeholder
                .lines()
                .all(|line| line.is_empty() || line.starts_with("//")),
            "{placeholder}"
        );
    }
}
