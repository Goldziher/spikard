//! Removes the panics from the Rust that alef generates for Node, PHP, Ruby and Elixir.
//!
//! alef writes `unwrap`, `expect` and `unreachable!` into some templates. A panic there aborts the host
//! process or reaches it as an error without a type. Each function here rewrites the sources of one
//! binding crate, so that the failure becomes the error of that host. `scripts/check_binding_panics.py`
//! checks the committed files.

use alef::core::backend::GeneratedFile;
use anyhow::{Context as _, Result, ensure};
use std::ops::Range;
use std::path::Path;

const NODE_LIB: &str = "crates/spikard-node/src/lib.rs";
const PHP_LIB: &str = "crates/spikard-php/src/lib.rs";
const RUBY_LIB: &str = "packages/ruby/ext/spikard_rb/src/lib.rs";
const ELIXIR_LIB: &str = "packages/elixir/native/spikard_nif/src/lib.rs";

/// How often the text of an [`Edit`] occurs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Occurs {
    /// At least once. alef always writes this text, so its absence means that a template changed.
    Always,
    /// Any number of times, because it depends on the API.
    Sometimes,
}

/// A replacement in one generated file. `old` matches whatever white space the file has.
struct Edit {
    old: &'static str,
    new: &'static str,
    occurs: Occurs,
}

const fn always(old: &'static str, new: &'static str) -> Edit {
    Edit {
        old,
        new,
        occurs: Occurs::Always,
    }
}

const fn sometimes(old: &'static str, new: &'static str) -> Edit {
    Edit {
        old,
        new,
        occurs: Occurs::Sometimes,
    }
}

const NODE_EDITS: &[Edit] = &[
    always(
        ".build() .expect(\"failed to create the Tokio runtime\"); \
         napi::bindgen_prelude::create_custom_tokio_runtime(runtime);",
        ".build();
    // Without a custom runtime napi-rs builds its own, which has a smaller stack.
    if let Ok(runtime) = runtime {
        napi::bindgen_prelude::create_custom_tokio_runtime(runtime);
    }",
    ),
    sometimes(
        "index: usize, ) -> &'g T {",
        "index: usize,\n) -> napi::Result<&'g T> {",
    ),
    sometimes(
        ".expect(\"the first occurrence of a handle holds its guard\")",
        ".ok_or_else(|| napi::Error::from_reason(\"no guard for the first occurrence of a handle\"))",
    ),
    sometimes(
        ".lock().unwrap()",
        ".lock().map_err(|error| napi::Error::from_reason(error.to_string()))?",
    ),
];

const PHP_EDITS: &[Edit] = &[
    always(
        "fn get(&self) -> &'static tokio::runtime::Runtime {",
        "fn get(&self) -> std::io::Result<&'static tokio::runtime::Runtime> {",
    ),
    always(
        "if *owner == process { return runtime;",
        "if *owner == process {\n                    return Ok(runtime);",
    ),
    always(".build() .expect(\"Failed to create Tokio runtime\"),", ".build()?,"),
    always("return &built.1;", "return Ok(&built.1);"),
    always(
        "fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {",
        "fn block_on<F: std::future::Future>(&self, future: F) -> std::io::Result<F::Output> {",
    ),
    always("let runtime = self.get();", "let runtime = self.get()?;"),
    always(
        "stacker::grow(Self::WORKER_RUNTIME_STACK_SIZE_BYTES, || runtime.block_on(future))",
        "Ok(stacker::grow(Self::WORKER_RUNTIME_STACK_SIZE_BYTES, || runtime.block_on(future)))",
    ),
    sometimes(
        ".lock().unwrap()",
        ".lock().map_err(|error| PhpException::from_message(error.to_string()))?",
    ),
    sometimes(
        "_ => unreachable!(\"unrecognised tag for flat enum, not constructible from PHP\"),",
        "_ => UnrecognisedTag::from_tag(&val.type_tag),",
    ),
    // alef panics on an integer that the core type cannot hold, mostly in `From` impls, which cannot
    // fail. The conversion records the message and `__alef_catch_panic` returns it as the exception.
    sometimes("|_| panic!(", "|_| alef_out_of_range("),
    always(
        "std::panic::catch_unwind(std::panic::AssertUnwindSafe(body))",
        "std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| alef_check_ranges(body)))",
    ),
    sometimes(
        ".unwrap_or_else(|e| panic!(\"invalid `method`: {e}\"))",
        ".map_err(|e| PhpException::from_message(format!(\"invalid `method`: {e}\")))?",
    ),
    always(
        "pub security_schemes: HashMap<String, SecuritySchemeInfo>,",
        "#[serde(deserialize_with = \"deserialize_security_schemes\")]\n    \
         pub security_schemes: HashMap<String, SecuritySchemeInfo>,",
    ),
    // PHP calls `get_module` before it can receive an error, and a panic there aborts as well.
    always(
        "::std::unreachable!(\"a module with literal name and version always builds\")",
        "::std::process::abort()",
    ),
];

/// Rust items for the PHP library that [`PHP_EDITS`] refers to.
///
/// `SecuritySchemeInfo::from_json` rejects an unknown tag, but a scheme nested in an `OpenApiConfig` is
/// parsed by serde, which accepts any.
const PHP_ITEMS: &str = r#"
std::thread_local! {
    /// The first integer that a conversion on this thread could not hold.
    static ALEF_RANGE_ERROR: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Record that an integer does not fit. The value returned is only a placeholder, because
/// `alef_check_ranges` discards the result that holds it.
fn alef_out_of_range<T: Default>(message: &'static str) -> T {
    ALEF_RANGE_ERROR.set(ALEF_RANGE_ERROR.get().or(Some(message)));
    T::default()
}

/// Run a method body and replace its result by an exception when a conversion in it did not fit.
fn alef_check_ranges<T>(body: impl FnOnce() -> PhpResult<T>) -> PhpResult<T> {
    ALEF_RANGE_ERROR.set(None);
    let result = body();
    match ALEF_RANGE_ERROR.take() {
        Some(message) => Err(PhpException::from_message(message.to_owned())),
        None => result,
    }
}

/// Parse security schemes and reject a type that the core does not have.
fn deserialize_security_schemes<'de, D>(
    deserializer: D,
) -> std::result::Result<HashMap<String, SecuritySchemeInfo>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let schemes = <HashMap<String, SecuritySchemeInfo> as serde::Deserialize>::deserialize(deserializer)?;
    for (name, scheme) in &schemes {
        if !matches!(scheme.type_tag.as_str(), "http" | "apiKey") {
            return Err(serde::de::Error::custom(format!(
                "security scheme `{name}`: unknown type `{}`, expected `http` or `apiKey`",
                scheme.type_tag
            )));
        }
    }
    Ok(schemes)
}

/// The core value for a tag that no variant has. The parsers reject such a tag, and `From` cannot fail.
trait UnrecognisedTag {
    fn from_tag(tag: &str) -> Self;
}

impl UnrecognisedTag for spikard_http::SecuritySchemeInfo {
    fn from_tag(tag: &str) -> Self {
        Self::Http {
            scheme: tag.to_owned(),
            bearer_format: None,
        }
    }
}

/// The server refuses to start with an empty secret, so an unknown key source cannot turn off the check.
impl UnrecognisedTag for spikard::JwtKeySource {
    fn from_tag(_tag: &str) -> Self {
        Self::Secret {
            secret: Default::default(),
        }
    }
}

impl UnrecognisedTag for spikard::SnapshotError {
    fn from_tag(tag: &str) -> Self {
        Self::Decompression(format!("unrecognised snapshot error `{tag}`"))
    }
}
"#;

const RUBY_EDITS: &[Edit] = &[
    // The next lines resume the unwinding, which magnus turns into a Ruby exception.
    always(
        "state.result.expect(\"Alef Magnus callback did not run\")",
        "state\n        .result\n        \
         .unwrap_or_else(|| Err(Box::new(\"Alef Magnus callback did not run\")))",
    ),
    always(
        "state.result.expect(\"Alef Magnus GVL callback did not run\")",
        "state\n        .result\n        \
         .unwrap_or_else(|| Err(Box::new(\"Alef Magnus GVL callback did not run\")))",
    ),
];

/// Applied when the API has an async method, which makes alef write the shared runtime.
const RUBY_RUNTIME_EDITS: &[Edit] = &[
    always(
        "fn alef_magnus_runtime() -> &'static tokio::runtime::Runtime {",
        "fn alef_magnus_runtime() -> Result<&'static tokio::runtime::Runtime, magnus::Error> {",
    ),
    always(
        "if *owner == process { return runtime;",
        "if *owner == process {\n                return Ok(runtime);",
    ),
    always(
        ".build() .expect(\"failed to build the shared Ruby runtime\"),",
        ".build()\n                    .map_err(alef_magnus_runtime_error)?,",
    ),
    always("return &built.1;", "return Ok(&built.1);"),
    sometimes(
        "let result = alef_magnus_block_on(move || { alef_magnus_runtime().block_on(",
        "let runtime = alef_magnus_runtime()?;\n        \
         let result = alef_magnus_block_on(move || {\n            runtime.block_on(",
    ),
    sometimes(
        "let result = alef_magnus_block_on(move || alef_magnus_runtime().block_on(",
        "let runtime = alef_magnus_runtime()?;\n        \
         let result = alef_magnus_block_on(move || runtime.block_on(",
    ),
];

const RUBY_RUNTIME_ITEMS: &str = r#"
/// The Ruby error for a Tokio runtime that the system refused.
fn alef_magnus_runtime_error(error: std::io::Error) -> magnus::Error {
    // SAFETY: only `alef_magnus_runtime` calls this, from a Ruby method that holds the GVL.
    let ruby = unsafe { magnus::Ruby::get_unchecked() };
    magnus::Error::new(
        ruby.exception_runtime_error(),
        format!("failed to build the Tokio runtime: {error}"),
    )
}
"#;

const ELIXIR_EDITS: &[Edit] = &[
    always(
        "::rustler::Term::map_from_term_arrays(env, &keys, &values).unwrap()",
        "::rustler::Term::map_from_term_arrays(env, &keys, &values)\n            \
         .unwrap_or_else(|error| alef_encode_failure(env, &error))",
    ),
    sometimes(
        "let atom = ::rustler::types::atom::Atom::from_str(env, name).expect(\"variant atom\"); \
         ::rustler::Encoder::encode(&atom, env)",
        "match ::rustler::types::atom::Atom::from_str(env, name) {
                Ok(atom) => ::rustler::Encoder::encode(&atom, env),
                Err(error) => alef_encode_failure(env, &error),
            }",
    ),
    sometimes(
        ".expect(\"map_put\")",
        ".unwrap_or_else(|error| alef_encode_failure(env, &error))",
    ),
    always(
        "fn alef_nif_runtime() -> &'static tokio::runtime::Runtime {",
        "fn alef_nif_runtime() -> std::io::Result<&'static tokio::runtime::Runtime> {",
    ),
    always(
        "RUNTIME.get_or_init(|| { const NIF_RUNTIME_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024; \
         tokio::runtime::Builder::new_multi_thread()",
        "const NIF_RUNTIME_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;
    if let Some(runtime) = RUNTIME.get() {
        return Ok(runtime);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()",
    ),
    // Two calls can both build a runtime. The first one stored is kept and the other one dropped.
    always(
        ".build() .expect(\"failed to build the shared NIF runtime\") })",
        ".build()?;\n    Ok(RUNTIME.get_or_init(|| runtime))",
    ),
];

/// `Encoder::encode` returns a term, never an error, so a failure is encoded as `{:error, reason}`.
const ELIXIR_ITEMS: &str = r#"
/// The term `{:error, reason}`, in place of a value that cannot be encoded.
fn alef_encode_failure<'a>(env: ::rustler::Env<'a>, error: &::rustler::Error) -> ::rustler::Term<'a> {
    let reason = format!("cannot encode the value: {error:?}");
    ::rustler::Encoder::encode(&(::rustler::types::atom::error(), reason), env)
}
"#;

/// Remove the panics from the Node binding.
///
/// alef renders `service.rs` with the `host_app_inner_accessor` of `alef.toml`, which returns the error.
///
/// # Errors
///
/// Returns an error if alef rendered `lib.rs` in an unknown form.
pub fn remove_from_node(files: &mut [GeneratedFile]) -> Result<()> {
    apply(source(files, Path::new(NODE_LIB))?, NODE_EDITS)
}

/// Remove the panics from the PHP extension.
///
/// # Errors
///
/// Returns an error if alef rendered `lib.rs` in an unknown form.
pub fn remove_from_php(files: &mut [GeneratedFile]) -> Result<()> {
    let library = source(files, Path::new(PHP_LIB))?;
    apply(library, PHP_EDITS)?;
    ensure!(
        !library.content.contains("panic!("),
        "{PHP_LIB}: a panic has no rewrite; check whether an alef template changed"
    );
    ensure!(
        !library.content.contains("WORKER_RUNTIME.block_on("),
        "{PHP_LIB}: an async method ignores the error of WORKER_RUNTIME.block_on"
    );
    library.content.push_str(PHP_ITEMS);
    Ok(())
}

/// Remove the panics from the Ruby extension. `magnus::transform` rewrites the service glue.
///
/// # Errors
///
/// Returns an error if alef rendered `lib.rs` in an unknown form.
pub fn remove_from_ruby(files: &mut [GeneratedFile]) -> Result<()> {
    let library = source(files, Path::new(RUBY_LIB))?;
    apply(library, RUBY_EDITS)?;
    if library.content.contains("fn alef_magnus_runtime()") {
        apply(library, RUBY_RUNTIME_EDITS)?;
        ensure!(
            !library.content.contains("alef_magnus_runtime()."),
            "{RUBY_LIB}: a call ignores the error of alef_magnus_runtime"
        );
        library.content.push_str(RUBY_RUNTIME_ITEMS);
    }
    Ok(())
}

/// Remove the panics from the Elixir NIF library. `rustler::transform` adds the service glue.
///
/// # Errors
///
/// Returns an error if alef rendered a file in an unknown form.
pub fn remove_from_elixir(files: &mut [GeneratedFile]) -> Result<()> {
    let library = source(files, Path::new(ELIXIR_LIB))?;
    apply(library, ELIXIR_EDITS)?;
    library.content = checked_resource_registrations(&library.content);
    library.content.push_str(ELIXIR_ITEMS);
    Ok(())
}

/// Make `on_load` return `false` when a resource type is refused, so that the BEAM reports the failed load.
fn checked_resource_registrations(library: &str) -> String {
    let mut out = String::with_capacity(library.len());
    for line in library.split_inclusive('\n') {
        let registration = line
            .split_once(".expect(\"Failed to register resource type ")
            .map(|(call, _)| call.trim())
            .filter(|call| call.starts_with("env.register::<"));
        match registration {
            Some(call) => {
                out.push_str("    if ");
                out.push_str(call);
                out.push_str(".is_err() {\n        return false;\n    }\n");
            }
            None => out.push_str(line),
        }
    }
    out
}

fn source<'a>(files: &'a mut [GeneratedFile], path: &Path) -> Result<&'a mut GeneratedFile> {
    files
        .iter_mut()
        .find(|file| file.path == path)
        .with_context(|| format!("{}: not among the generated files", path.display()))
}

/// Apply every edit to `file`.
fn apply(file: &mut GeneratedFile, edits: &[Edit]) -> Result<()> {
    for edit in edits {
        let mut out = String::with_capacity(file.content.len());
        let mut rest = file.content.as_str();
        let mut found = 0_usize;
        while let Some(range) = find(rest, edit.old) {
            out.push_str(&rest[..range.start]);
            out.push_str(edit.new);
            rest = &rest[range.end..];
            found += 1;
        }
        ensure!(
            found > 0 || edit.occurs == Occurs::Sometimes,
            "{}: found no {:?}; check whether an alef template changed",
            file.path.display(),
            edit.old
        );
        out.push_str(rest);
        file.content = out;
    }
    Ok(())
}

/// The first place where `text` has the characters of `pattern`, not counting white space in either.
///
/// alef joins some statements on one line and the formatter runs later, so the line breaks are unknown.
fn find(text: &str, pattern: &str) -> Option<Range<usize>> {
    let first = pattern.chars().find(|character| !character.is_whitespace())?;
    text.match_indices(first)
        .find_map(|(start, _)| Some(start..start + matched_length(&text[start..], pattern)?))
}

/// The length of the start of `text` that has the characters of `pattern`.
fn matched_length(text: &str, pattern: &str) -> Option<usize> {
    let mut characters = text.char_indices().filter(|(_, character)| !character.is_whitespace());
    let mut end = 0;
    for expected in pattern.chars().filter(|character| !character.is_whitespace()) {
        let (index, character) = characters.next()?;
        if character != expected {
            return None;
        }
        end = index + character.len_utf8();
    }
    Some(end)
}

#[cfg(test)]
mod tests {
    use super::{
        ELIXIR_LIB, NODE_LIB, PHP_ITEMS, PHP_LIB, RUBY_LIB, find, remove_from_elixir, remove_from_node,
        remove_from_php, remove_from_ruby,
    };
    use crate::emit::service_api::{crate_config, render_named};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    const PANICS: &[&str] = &[".unwrap()", ".expect(", "panic!", "unreachable!"];

    fn file(path: impl Into<PathBuf>, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: path.into(),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    fn assert_no_panic(file: &GeneratedFile) {
        assert!(!file.content.is_empty());
        for panic in PANICS {
            assert!(
                !file.content.contains(panic),
                "{} contains {panic}:\n{}",
                file.path.display(),
                file.content
            );
        }
    }

    fn surface_with_app() -> ApiSurface {
        let entrypoint = |method: &str, kind| EntrypointDef {
            method: method.to_owned(),
            kind,
            is_async: matches!(kind, EntrypointKind::Run),
            params: Vec::new(),
            return_type: TypeRef::Unit,
            error_type: None,
            doc: String::new(),
        };
        ApiSurface {
            crate_name: "spikard".to_owned(),
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: MethodDef {
                    name: "new".to_owned(),
                    is_static: true,
                    ..MethodDef::default()
                },
                configurators: Vec::new(),
                registrations: Vec::new(),
                entrypoints: vec![
                    entrypoint("run", EntrypointKind::Run),
                    entrypoint("into_router", EntrypointKind::Finalize),
                ],
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    fn rendered_service(language: Language) -> GeneratedFile {
        let api = surface_with_app();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        render_named(&api, language, &config, "service.rs").unwrap()
    }

    const NODE_SOURCE: &str = r#"    let runtime = tokio::runtime::Builder::new_multi_thread()
        .build()
        .expect("failed to create the Tokio runtime");
    napi::bindgen_prelude::create_custom_tokio_runtime(runtime);
}
fn alef_borrow_distinct<'g, T, const N: usize>(
    index: usize,
) -> &'g T {
    guards[first.unwrap_or(index)].as_deref().expect("the first occurrence of a handle holds its guard")
}
fn route(&self) -> Result<JsApp> { self.inner.lock().unwrap().route(path).map_err(alef_napi_err)?; }
"#;

    #[test]
    fn node_reports_a_poisoned_lock_and_keeps_the_default_runtime() {
        let mut files = [file(NODE_LIB, NODE_SOURCE)];
        remove_from_node(&mut files).unwrap();

        assert_no_panic(&files[0]);
        let content = &files[0].content;
        assert!(content.contains("if let Ok(runtime) = runtime {"));
        assert!(content.contains(") -> napi::Result<&'g T> {"));
        assert!(
            content.contains(
                "self.inner.lock().map_err(|error| napi::Error::from_reason(error.to_string()))?.route(path)"
            )
        );
    }

    #[test]
    fn the_node_service_glue_returns_the_error_of_a_poisoned_lock() {
        let service = rendered_service(Language::Node);
        assert_no_panic(&service);
        assert!(service.content.contains("self.inner.lock().map_err("));
    }

    const PHP_SOURCE: &str = r#"pub struct OpenApiConfig {
    #[serde(default)]
    pub security_schemes: HashMap<String, SecuritySchemeInfo>,
}
impl AlefPhpRuntime {
    fn get(&self) -> &'static tokio::runtime::Runtime {
        if let Some((owner, runtime)) = published {
            if *owner == process {
                return runtime;
            }
        }
        let built = Box::leak(Box::new((
            process,
            tokio::runtime::Builder::new_multi_thread()
                .build()
                .expect("Failed to create Tokio runtime"),
        )));
        return &built.1;
    }
    fn block_on<F: std::future::Future>(&self, future: F) -> F::Output {
        let runtime = self.get();
        stacker::grow(Self::WORKER_RUNTIME_STACK_SIZE_BYTES, || runtime.block_on(future))
    }
}
        match val.type_tag.as_str() {
            _ => unreachable!("unrecognised tag for flat enum, not constructible from PHP"),
        }
                    .unwrap_or_else(|_| ::std::unreachable!("a module with literal name and version always builds"));
            max_queue_size: usize::try_from(val.max_queue_size)
                .unwrap_or_else(|_| panic!("`max_queue_size` is outside the valid usize range")),
                        serde_json::from_str(&method).unwrap_or_else(|e| panic!("invalid `method`: {e}")),
fn __alef_catch_panic<T>(body: impl FnOnce() -> PhpResult<T>) -> PhpResult<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|payload| {
"#;

    #[test]
    fn php_rejects_an_unknown_security_scheme_where_it_is_parsed() {
        let mut files = [file(PHP_LIB, PHP_SOURCE)];
        remove_from_php(&mut files).unwrap();

        assert_no_panic(&files[0]);
        let content = &files[0].content;
        assert!(content.contains(
            "    #[serde(default)]\n    #[serde(deserialize_with = \"deserialize_security_schemes\")]\n    \
             pub security_schemes: HashMap<String, SecuritySchemeInfo>,"
        ));
        assert!(content.contains("fn get(&self) -> std::io::Result<&'static tokio::runtime::Runtime> {"));
        assert_eq!(content.matches("fn deserialize_security_schemes<").count(), 1);
        assert_eq!(
            content
                .matches("_ => UnrecognisedTag::from_tag(&val.type_tag),")
                .count(),
            1
        );
    }

    /// alef writes the arm that calls `UnrecognisedTag` for each of these enums.
    #[test]
    fn every_internally_tagged_enum_of_the_core_has_a_value_for_an_unknown_tag() {
        let mut enums = Vec::new();
        for source in [
            include_str!("../../../spikard-core/src/security.rs"),
            include_str!("../../../spikard-http/src/openapi/mod.rs"),
        ] {
            for (_, after) in source
                .match_indices("\n#[serde(tag = ")
                .map(|(at, _)| source.split_at(at))
            {
                let (_, declaration) = after.split_once("\npub enum ").unwrap();
                enums.push(declaration.split_once(" {").unwrap().0);
            }
        }
        assert_eq!(enums, ["JwtKeySource", "SecuritySchemeInfo"]);
        for name in enums {
            let implementations = PHP_ITEMS.lines().filter(|line| {
                line.starts_with("impl UnrecognisedTag for ") && line.ends_with(&format!("::{name} {{"))
            });
            assert_eq!(implementations.count(), 1, "{name}");
        }
    }

    #[test]
    fn php_throws_for_an_integer_out_of_range() {
        let mut files = [file(PHP_LIB, PHP_SOURCE)];
        remove_from_php(&mut files).unwrap();

        let content = &files[0].content;
        assert!(content.contains(
            ".unwrap_or_else(|_| alef_out_of_range(\"`max_queue_size` is outside the valid usize range\")),"
        ));
        assert!(content.contains("AssertUnwindSafe(|| alef_check_ranges(body)))"));
        assert!(content.contains(".map_err(|e| PhpException::from_message(format!(\"invalid `method`: {e}\")))?"));
        assert_eq!(content.matches("fn alef_out_of_range<").count(), 1);
    }

    #[test]
    fn a_php_panic_without_a_rewrite_stops_generation() {
        let source = format!("{PHP_SOURCE}let value = panic!(\"new\");\n");
        let error = remove_from_php(&mut [file(PHP_LIB, &source)]).unwrap_err();
        assert!(error.to_string().contains("a panic has no rewrite"), "{error}");
    }

    #[test]
    fn a_php_call_that_drops_the_runtime_error_stops_generation() {
        let source = format!("{PHP_SOURCE}let result = WORKER_RUNTIME.block_on(async {{}});\n");
        let error = remove_from_php(&mut [file(PHP_LIB, &source)]).unwrap_err();
        assert!(error.to_string().contains("WORKER_RUNTIME.block_on"), "{error}");
    }

    const RUBY_GVL_SOURCE: &str = r#"    match state.result.expect("Alef Magnus callback did not run") {
    match state.result.expect("Alef Magnus GVL callback did not run") {
"#;

    const RUBY_RUNTIME_SOURCE: &str = r#"fn alef_magnus_runtime() -> &'static tokio::runtime::Runtime {
            if *owner == process {
                return runtime;
            }
                    .build()
                    .expect("failed to build the shared Ruby runtime"),
            return &built.1;
}
        let result = alef_magnus_block_on(move || {
            alef_magnus_runtime().block_on(async { inner.graphql(&query).await })
        })?;
"#;

    #[test]
    fn ruby_raises_when_the_runtime_cannot_be_built() {
        let mut files = [file(RUBY_LIB, &format!("{RUBY_GVL_SOURCE}{RUBY_RUNTIME_SOURCE}"))];
        remove_from_ruby(&mut files).unwrap();

        assert_no_panic(&files[0]);
        let content = &files[0].content;
        assert!(content.contains("let runtime = alef_magnus_runtime()?;"));
        assert!(content.contains("runtime.block_on(async { inner.graphql(&query).await })"));
        assert_eq!(content.matches("fn alef_magnus_runtime_error(").count(), 1);
    }

    #[test]
    fn a_ruby_library_without_async_methods_has_no_runtime_to_change() {
        let mut files = [file(RUBY_LIB, RUBY_GVL_SOURCE)];
        remove_from_ruby(&mut files).unwrap();
        assert_no_panic(&files[0]);
        assert!(!files[0].content.contains("alef_magnus_runtime"));
    }

    const ELIXIR_SOURCE: &str = r#"        ::rustler::Term::map_from_term_arrays(env, &keys, &values).unwrap()
            let atom = ::rustler::types::atom::Atom::from_str(env, name).expect("variant atom");
            ::rustler::Encoder::encode(&atom, env)
                let payload = ::rustler::Term::map_new(env)
                    .map_put(atom("scheme"), ::rustler::Encoder::encode(field_0, env))
                    .expect("map_put");
fn alef_nif_runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RUNTIME.get_or_init(|| {
        const NIF_RUNTIME_STACK_SIZE_BYTES: usize = 16 * 1024 * 1024;
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to build the shared NIF runtime")
    })
}
fn on_load(env: rustler::Env, _info: rustler::Term) -> bool {
    env.register::<RouteBuilder>().expect("Failed to register resource type RouteBuilder");
    true
}
"#;

    #[test]
    fn elixir_returns_errors_from_the_library() {
        let mut files = [file(ELIXIR_LIB, ELIXIR_SOURCE)];
        remove_from_elixir(&mut files).unwrap();

        assert_no_panic(&files[0]);
        let library = &files[0].content;
        assert!(
            library
                .contains("    if env.register::<RouteBuilder>().is_err() {\n        return false;\n    }\n    true\n")
        );
        assert!(library.contains("            .build()?;\n    Ok(RUNTIME.get_or_init(|| runtime))\n}\n"));
        assert_eq!(library.matches("alef_encode_failure(env, &error)").count(), 3);
        assert_no_panic(&file(
            "service.rs",
            include_str!("../templates/rustler/service.rs.jinja"),
        ));
    }

    #[test]
    fn an_unknown_library_form_stops_generation() {
        let error = remove_from_node(&mut [file(NODE_LIB, "fn other() {}\n")]).unwrap_err();
        assert!(
            error.to_string().starts_with(&format!("{NODE_LIB}: found no ")),
            "{error}"
        );

        let error = remove_from_ruby(&mut []).unwrap_err();
        assert_eq!(error.to_string(), format!("{RUBY_LIB}: not among the generated files"));
    }

    #[test]
    fn a_match_ignores_white_space() {
        assert_eq!(find("a.lock()\n    .unwrap()?", ".lock().unwrap()"), Some(1..22));
        assert_eq!(find("a.lock().unwrap_or(1)", ".lock().unwrap()"), None);
        assert_eq!(find(".lock().lock().unwrap()", ".lock().unwrap()"), Some(7..23));
        assert_eq!(find("", ".lock()"), None);
    }

    #[test]
    fn the_configured_accessor_does_not_panic() {
        let config: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let services = config["crates"][0]["services"].as_array().unwrap();
        let accessors: Vec<&str> = services
            .iter()
            .filter_map(|service| service.get("host_app_inner_accessor")?.as_str())
            .collect();
        assert_eq!(accessors.len(), 1);
        assert!(!accessors[0].contains("expect(") && !accessors[0].contains("unwrap()"));
    }

    #[test]
    fn the_paths_name_the_committed_libraries() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        for path in [NODE_LIB, PHP_LIB, RUBY_LIB, ELIXIR_LIB] {
            assert!(root.join(path).is_file(), "{path}");
        }
    }
}
