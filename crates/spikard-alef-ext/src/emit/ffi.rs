//! Rewrites of alef's C ABI crate, `crates/spikard-ffi`.

use super::rewrite::replace_exactly;
use super::service_api::{self, SERVICE_FILE};
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::{ApiSurface, EntrypointKind, TypeRef};
use anyhow::{Context as _, Result, ensure};
use std::collections::BTreeSet;
use std::path::Path;

const LIB: &str = "crates/spikard-ffi/src/lib.rs";
const CBINDGEN: &str = "crates/spikard-ffi/cbindgen.toml";
const SOURCES: &str = "crates/spikard-ffi/src";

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

/// The panic guard alef writes into the service glue. Unlike the guard in `lib.rs`, it neither clears
/// the last error nor reports a panic there.
const LOCAL_PANIC_GUARD: &str = "\
fn catch_ffi_panic<T>(fallback: T, body: impl FnOnce() -> T) -> T {
    match panic::catch_unwind(panic::AssertUnwindSafe(body)) {
        Ok(value) => value,
        Err(_) => fallback,
    }
}
";

const PARENT_IMPORT: &str = "use super::{AlefHandle, HandleError, ";
const PARENT_IMPORT_WITH_GUARD: &str = "use super::{AlefHandle, HandleError, catch_ffi_panic, ";

const OWNER_PARAMETER: &str = "\n    owner: AlefHandle";
const OWNER_CHECK: &str = "    if owner == 0 {\n";
const REPORTED_OWNER_CHECK: &str = "    if owner == 0 {\n        set_handle_error(&HandleError::InvalidZero);\n";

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

/// Rewrite the generated C ABI crate.
///
/// - Compile the service glue from a file this extension can rewrite, and set the last error on
///   every rejected argument.
/// - Drop the forward declarations no exported function uses.
/// - Describe the runtime stack size without naming another project's features.
///
/// # Errors
///
/// Returns an error if alef output has a form a rewrite does not recognize.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if !api.services.is_empty() {
        service_api::take_over(api, Language::Ffi, files)?;
        let service = Path::new(SOURCES).join(SERVICE_FILE);
        report_rejected_arguments(files, &service)?;
    }
    neutralize_runtime_comment(files)?;
    let pointees = pointee_types(files);
    let config = files
        .iter_mut()
        .find(|file| file.path == Path::new(CBINDGEN))
        .with_context(|| format!("{CBINDGEN}: not among the generated files"))?;
    config.content = drop_unused_declarations(&config.content, &pointees)?;
    Ok(())
}

fn neutralize_runtime_comment(files: &mut [GeneratedFile]) -> Result<()> {
    let count = files
        .iter()
        .filter(|file| file.path == Path::new(LIB))
        .map(|file| file.content.matches(RUNTIME_CONSTANT).count())
        .sum();
    replace_exactly(files, Path::new(LIB), RUNTIME_COMMENT, NEUTRAL_RUNTIME_COMMENT, count)
}

/// Make every service function that rejects an argument say why in the last error.
///
/// alef checks the owner handle and the string parameters first, but returns the failure code without
/// a message. The panic guard of `lib.rs` replaces the local one, so a panic is reported as well and
/// an old error does not outlive the next call.
fn report_rejected_arguments(files: &mut [GeneratedFile], service: &Path) -> Result<()> {
    let content = files
        .iter()
        .find(|file| file.path == service)
        .map(|file| file.content.clone())
        .with_context(|| format!("{}: not among the generated files", service.display()))?;
    let owners = content.matches(OWNER_PARAMETER).count();
    ensure!(owners > 0, "{}: no function takes an owner", service.display());

    replace_exactly(files, service, LOCAL_PANIC_GUARD, "", 1)?;
    replace_exactly(files, service, PARENT_IMPORT, PARENT_IMPORT_WITH_GUARD, 1)?;
    replace_exactly(files, service, OWNER_CHECK, REPORTED_OWNER_CHECK, owners)?;

    let strings: Vec<&str> = content.lines().filter_map(string_parameter).collect();
    for name in strings.iter().collect::<BTreeSet<_>>() {
        let count = strings.iter().filter(|other| *other == name).count();
        // ~keep alef puts the comment before the semicolon; the formatter moves it afterwards.
        let check = format!("    if {name}.is_null() {{\n        return 1 // Error: null pointer;\n    }}\n");
        let reported = format!(
            "    if {name}.is_null() {{\n        \
             set_last_error(1, \"Null pointer passed for parameter '{name}'\");\n        \
             return 1;\n    }}\n"
        );
        replace_exactly(files, service, &check, &reported, count)?;
    }
    Ok(())
}

/// The name in a parameter line `    name: *const c_char`, without the callback parameters.
fn string_parameter(line: &str) -> Option<&str> {
    let (name, ty) = line.strip_prefix("    ")?.split_once(": ")?;
    (ty.trim_end_matches(',') == "*const c_char").then_some(name)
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
        CBINDGEN, LIB, NEUTRAL_RUNTIME_COMMENT, RUNTIME_COMMENT, RUNTIME_CONSTANT, drop_unused_declarations,
        hide_consuming_entrypoints, neutralize_runtime_comment, pointee_types, report_rejected_arguments,
    };
    use crate::emit::service_api::{crate_config, render_named};
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{
        ApiSurface, EntrypointDef, EntrypointKind, HandlerContractDef, MethodDef, ParamDef, RegistrationDef,
        RegistrationVariant, ServiceDef, TypeDef, TypeRef, WrapperConstructorArg, WrapperConstructorCall,
    };
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};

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

    #[test]
    fn a_rejected_argument_sets_the_last_error() {
        let mut api = surface();
        hide_consuming_entrypoints(&mut api);
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let service = render_named(&api, Language::Ffi, &config, "service.rs").unwrap();
        let path = service.path.clone();
        let mut files = vec![service];
        report_rejected_arguments(&mut files, &path).unwrap();

        let content = &files[0].content;
        assert_eq!(content.matches("if owner == 0 {").count(), 3);
        assert_eq!(
            content.matches("set_handle_error(&HandleError::InvalidZero);").count(),
            3
        );
        assert_eq!(
            content
                .matches("set_last_error(1, \"Null pointer passed for parameter 'path'\");")
                .count(),
            1
        );
        assert!(!content.contains("// Error: null pointer;"));
        assert!(!content.contains("fn catch_ffi_panic"));
        assert!(content.contains("use super::{AlefHandle, HandleError, catch_ffi_panic, "));
    }

    #[test]
    fn service_glue_without_an_owner_is_an_error() {
        let mut files = vec![file("service.rs", "fn other() {}\n")];
        let error = report_rejected_arguments(&mut files, Path::new("service.rs")).unwrap_err();
        assert_eq!(error.to_string(), "service.rs: no function takes an owner");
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
}
