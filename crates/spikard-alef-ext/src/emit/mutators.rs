//! Methods that change their object, in the bindings that hold the object by value.
//!
//! `Response::set_header` and `Response::set_cookie` take `&mut self` and return nothing. For a
//! type that is not opaque, alef rebuilds the core value from the fields of the binding object, calls
//! the method on that copy and drops it, or emits an empty body. The call has no effect and reports no
//! error. [`transform`] repairs the four bindings where this happens:
//!
//! - Elixir and Swift values are immutable, so the functions return the changed response.
//! - A WebAssembly object is mutable, so the methods change its headers.
//! - A Ruby object holds its fields in Rust without interior mutability. The extension removes the
//!   methods of alef, which were never registered, and defines them in `spikard/response.rb`.
//!
//! [`transform`] then fails on every method of this kind that still drops its result, so a new one
//! stops generation.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::{ApiSurface, MethodDef, ReceiverKind, TypeDef, TypeRef};
use anyhow::{Context as _, Result, bail, ensure};
use heck::{ToLowerCamelCase as _, ToSnakeCase as _};
use std::ops::Range;
use std::path::Path;

const RUBY_LIB: &str = "packages/ruby/ext/spikard_rb/src/lib.rs";
const ELIXIR_LIB: &str = "packages/elixir/native/spikard_nif/src/lib.rs";
const SWIFT_LIB: &str = "packages/swift/rust/src/lib.rs";
const SWIFT_API: &str = "packages/swift/Sources/Spikard/Spikard.swift";
const WASM_LIB: &str = "crates/spikard-wasm/src/lib.rs";

/// The type whose methods [`transform`] repairs, and the methods.
const RESPONSE: &str = "Response";
const RESPONSE_MUTATORS: [&str; 2] = ["set_header", "set_cookie"];

const ELIXIR_SET_HEADER: &str = "pub fn response_set_header(obj: Response, key: String, value: String) -> Response {
    let mut obj = obj;
    // Only the headers go through the core type, so that `content` stays byte for byte.
    let mut response = spikard::Response::new(None);
    response.headers = obj.headers;
    response.set_header(key, value);
    obj.headers = response.headers;
    obj
}";

const ELIXIR_SET_COOKIE: &str = "pub fn response_set_cookie(
    obj: Response,
    key: String,
    value: String,
    secure: bool,
    http_only: bool,
    max_age: Option<i64>,
    domain: Option<String>,
    path: Option<String>,
    same_site: Option<String>,
) -> Response {
    let mut obj = obj;
    let mut response = spikard::Response::new(None);
    response.headers = obj.headers;
    response.set_cookie(key, value, secure, http_only, max_age, domain, path, same_site);
    obj.headers = response.headers;
    obj
}";

const WASM_SET_HEADER: &str = "pub fn set_header(&mut self, key: String, value: String) {
        let mut response = spikard_http::Response::from(self.clone());
        response.set_header(key, value);
        self.headers = WasmResponse::from(response).headers.clone();
    }";

const WASM_SET_COOKIE: &str = "pub fn set_cookie(
        &mut self,
        key: String,
        value: String,
        secure: bool,
        http_only: bool,
        max_age: Option<i64>,
        domain: Option<String>,
        path: Option<String>,
        same_site: Option<String>,
    ) {
        let mut response = spikard_http::Response::from(self.clone());
        response.set_cookie(key, value, secure, http_only, max_age, domain, path, same_site);
        self.headers = WasmResponse::from(response).headers.clone();
    }";

/// What a Swift bridge function returns for a method without a result.
const SWIFT_EMPTY_RESULT: &str = "Ok(\"{}\".to_string())";
const SWIFT_CHANGED_RESULT: &str = "serde_json::to_string(&__self)\n        \
    .map_err(|e| AlefBridgeError::from(format!(\"Failed to serialize result: {}\", e)))";

/// Repair the methods of `Response` that change their object, and reject every other method of this
/// kind that the files of `language` emit on a copy.
///
/// # Errors
///
/// Returns an error if alef output no longer has the form that is rewritten, or if a method that
/// changes its object is emitted on a copy whose result is dropped.
pub fn transform(api: &ApiSurface, language: Language, files: &mut [GeneratedFile]) -> Result<()> {
    let present: Vec<&str> = mutators(api)
        .filter(|(typ, method)| typ.name == RESPONSE && RESPONSE_MUTATORS.contains(&method.name.as_str()))
        .map(|(_, method)| method.name.as_str())
        .collect();
    for method in present {
        match language {
            Language::Ruby => replace_item(files, RUBY_LIB, &format!("fn {method}("), "")?,
            Language::Elixir => {
                let text = if method == "set_header" {
                    ELIXIR_SET_HEADER
                } else {
                    ELIXIR_SET_COOKIE
                };
                replace_item(files, ELIXIR_LIB, &format!("pub fn response_{method}("), text)?;
            }
            Language::Wasm => {
                let text = if method == "set_header" {
                    WASM_SET_HEADER
                } else {
                    WASM_SET_COOKIE
                };
                replace_item(files, WASM_LIB, &format!("pub fn {method}("), text)?;
            }
            Language::Swift => return_the_swift_response(files, method)?,
            _ => {}
        }
    }
    reject_dropped_copies(api, language, files)
}

/// The methods of the value types that change their object and return nothing.
fn mutators(api: &ApiSurface) -> impl Iterator<Item = (&TypeDef, &MethodDef)> {
    api.types
        .iter()
        .filter(|typ| !typ.is_opaque && !typ.binding_excluded)
        .flat_map(|typ| typ.methods.iter().map(move |method| (typ, method)))
        .filter(|(_, method)| {
            method.receiver == Some(ReceiverKind::RefMut)
                && !method.is_static
                && !method.binding_excluded
                && matches!(method.return_type, TypeRef::Unit)
        })
}

/// Make the bridge function of `method` and its Swift caller return the changed response.
fn return_the_swift_response(files: &mut [GeneratedFile], method: &str) -> Result<()> {
    let marker = format!("pub fn response_{method}_from_json(");
    let (index, range) = single_item(files, SWIFT_LIB, &marker)?;
    let item = &files[index].content[range.clone()];
    ensure!(
        item.matches(SWIFT_EMPTY_RESULT).count() == 1,
        "{SWIFT_LIB}: `{marker}` no longer returns an empty result; check whether an alef template changed"
    );
    let item = item.replace(SWIFT_EMPTY_RESULT, SWIFT_CHANGED_RESULT);
    files[index].content.replace_range(range, &item);

    let swift_name = method.to_lower_camel_case();
    let bridge = format!("response_{method}_from_json").to_lower_camel_case();
    let (arguments, signature) = if method == "set_header" {
        ("selfString, key, value", "key: String, value: String")
    } else {
        (
            "selfString, key, value, secure, httpOnly, maxAge, domain, path, sameSite",
            "key: String, value: String, secure: Bool, httpOnly: Bool, maxAge: Int64?, domain: String?, \
             path: String?, sameSite: String?",
        )
    };
    let path = Path::new(SWIFT_API);
    replace_exactly(
        files,
        path,
        &format!("public func {swift_name}({signature}) throws  {{\n"),
        &format!("public func {swift_name}({signature}) throws -> Response {{\n"),
        1,
    )?;
    replace_exactly(
        files,
        path,
        &format!("_ = try alefBridgedCall {{ try RustBridge.{bridge}({arguments}) }}\n"),
        &format!(
            "let resultJson = try alefBridgedCall {{ try RustBridge.{bridge}({arguments}) }}.toString()\n        \
             return try JSONDecoder().decode(Response.self, from: Data(resultJson.utf8))\n"
        ),
        1,
    )
}

/// Fail if a method of [`mutators`] is emitted for `language` in a form that drops its result.
///
/// # Errors
///
/// Returns an error that names the file and the method.
pub fn reject_dropped_copies(api: &ApiSurface, language: Language, files: &[GeneratedFile]) -> Result<()> {
    for (typ, method) in mutators(api) {
        let name = &method.name;
        let (path, marker) = match language {
            Language::Ruby => (RUBY_LIB, format!("fn {name}(")),
            Language::Elixir => (ELIXIR_LIB, format!("fn {}_{name}(", typ.name.to_lowercase())),
            Language::Swift => (
                SWIFT_LIB,
                format!("pub fn {}_{name}_from_json(", typ.name.to_snake_case()),
            ),
            Language::Wasm => (WASM_LIB, format!("pub fn {name}(")),
            _ => return Ok(()),
        };
        for file in files.iter().filter(|file| file.path == Path::new(path)) {
            for range in items(&file.content, &marker) {
                let item: String = file.content[range]
                    .chars()
                    .filter(|character| !character.is_whitespace())
                    .collect();
                let drops = match language {
                    Language::Ruby => item.contains("letmutcore_self="),
                    Language::Elixir => item.contains("->()"),
                    Language::Swift => item.contains("Ok(\"{}\".to_string())"),
                    _ => item.contains(&format!("::from(self.clone()).{name}(")),
                };
                if drops {
                    bail!(
                        "{path}: `{}::{name}` changes its object, but {language} calls it on a copy and drops \
                         the result",
                        typ.name
                    );
                }
            }
        }
    }
    Ok(())
}

/// The ranges of the functions that `marker` starts, from the marker to the closing brace of the body.
///
/// The text that alef hands to the extension is not formatted, so a function is found by its braces
/// and not by its layout.
fn items(content: &str, marker: &str) -> Vec<Range<usize>> {
    content
        .match_indices(marker)
        .filter_map(|(start, _)| {
            let mut depth = 0_usize;
            for (offset, character) in content[start..].char_indices() {
                match character {
                    '{' => depth += 1,
                    '}' => {
                        depth = depth.checked_sub(1)?;
                        if depth == 0 {
                            return Some(start..start + offset + 1);
                        }
                    }
                    _ => {}
                }
            }
            None
        })
        .collect()
}

/// The index of the file at `path` and the range of the one function in it that `marker` starts.
fn single_item(files: &[GeneratedFile], path: &str, marker: &str) -> Result<(usize, Range<usize>)> {
    let index = files
        .iter()
        .position(|file| file.path == Path::new(path))
        .with_context(|| format!("{path}: not among the generated files"))?;
    let mut found = items(&files[index].content, marker);
    ensure!(
        found.len() == 1,
        "{path}: expected one function `{marker}`, found {}; check whether an alef template changed",
        found.len()
    );
    Ok((index, found.remove(0)))
}

fn replace_item(files: &mut [GeneratedFile], path: &str, marker: &str, new: &str) -> Result<()> {
    let (index, range) = single_item(files, path, marker)?;
    files[index].content.replace_range(range, new);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SWIFT_API, items, reject_dropped_copies, transform};
    use crate::emit::service_api::crate_config;
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, PrimitiveType, ReceiverKind, TypeDef, TypeRef};
    use std::path::Path;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const LANGUAGES: [Language; 4] = [Language::Ruby, Language::Elixir, Language::Swift, Language::Wasm];

    fn param(name: &str, ty: TypeRef, optional: bool) -> ParamDef {
        ParamDef {
            name: name.to_owned(),
            ty,
            optional,
            ..ParamDef::default()
        }
    }

    fn mutator(name: &str, params: Vec<ParamDef>) -> MethodDef {
        MethodDef {
            name: name.to_owned(),
            params,
            return_type: TypeRef::Unit,
            receiver: Some(ReceiverKind::RefMut),
            ..MethodDef::default()
        }
    }

    fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
        FieldDef {
            name: name.to_owned(),
            ty,
            optional,
            ..FieldDef::default()
        }
    }

    /// `spikard::Response` as alef extracts it, with its two methods that change it.
    fn surface() -> ApiSurface {
        let text = |name| param(name, TypeRef::String, false);
        let flag = |name| param(name, TypeRef::Primitive(PrimitiveType::Bool), false);
        let cookie = vec![
            text("key"),
            text("value"),
            flag("secure"),
            flag("http_only"),
            param("max_age", TypeRef::Primitive(PrimitiveType::I64), true),
            param("domain", TypeRef::String, true),
            param("path", TypeRef::String, true),
            param("same_site", TypeRef::String, true),
        ];
        ApiSurface {
            crate_name: "spikard".to_owned(),
            types: vec![TypeDef {
                name: "Response".to_owned(),
                rust_path: "spikard::Response".to_owned(),
                fields: vec![
                    field("content", TypeRef::Json, true),
                    field("status_code", TypeRef::Primitive(PrimitiveType::U16), false),
                    field(
                        "headers",
                        TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::String)),
                        false,
                    ),
                ],
                methods: vec![
                    mutator("set_header", vec![text("key"), text("value")]),
                    mutator("set_cookie", cookie),
                ],
                is_clone: true,
                has_default: true,
                has_serde: true,
                is_return_type: true,
                ..TypeDef::default()
            }],
            ..ApiSurface::default()
        }
    }

    fn alef_output(api: &ApiSurface, language: Language) -> Vec<GeneratedFile> {
        let mut config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        // The test surface has none of the types that `lenient_serde_types` names. Alef rejects such a name.
        if let Some(swift) = config.swift.as_mut() {
            swift.lenient_serde_types.clear();
        }
        try_get_backend(language)
            .unwrap()
            .generate_bindings(api, &config)
            .unwrap()
    }

    #[test]
    fn a_method_that_changes_a_dropped_copy_fails_generation() {
        let api = surface();
        for language in LANGUAGES {
            let files = alef_output(&api, language);
            let error = reject_dropped_copies(&api, language, &files).expect_err(&language.to_string());
            assert!(error.to_string().contains("drops"), "{error}");
        }
    }

    #[test]
    fn the_rewritten_bindings_keep_the_change() {
        let api = surface();
        for language in LANGUAGES {
            let mut files = alef_output(&api, language);
            transform(&api, language, &mut files).unwrap_or_else(|error| panic!("{language}: {error:#}"));
        }
    }

    #[test]
    fn swift_returns_the_changed_response() {
        let api = surface();
        let mut files = alef_output(&api, Language::Swift);
        transform(&api, Language::Swift, &mut files).unwrap();

        let swift = &files
            .iter()
            .find(|file| file.path == Path::new(SWIFT_API))
            .unwrap()
            .content;
        for name in ["setHeader", "setCookie"] {
            let signature = swift
                .lines()
                .find(|line| line.trim_start().starts_with(&format!("public func {name}(")))
                .unwrap_or_else(|| panic!("{name} is not in {SWIFT_API}"));
            assert!(signature.contains(") throws -> Response {"), "{signature}");
        }
    }

    #[test]
    fn a_new_method_of_this_kind_is_not_covered_and_fails() {
        let mut api = surface();
        api.types[0].methods.push(mutator("clear_headers", Vec::new()));
        for language in LANGUAGES {
            let mut files = alef_output(&api, language);
            let error = transform(&api, language, &mut files).expect_err(&language.to_string());
            assert!(error.to_string().contains("clear_headers"), "{language}: {error:#}");
        }
    }

    #[test]
    fn a_function_ends_at_the_brace_that_closes_its_body() {
        let content = "fn a() { if x { y(\"{}\") } }\nfn b() {}";
        let found: Vec<&str> = items(content, "fn a(")
            .into_iter()
            .map(|range| &content[range])
            .collect();
        assert_eq!(found, ["fn a() { if x { y(\"{}\") } }"]);
    }
}
