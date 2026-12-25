//! States why each `unsafe` block and `unsafe impl` of a binding crate is sound.
//!
//! alef leaves many of them without a `// SAFETY:` comment. This module adds the missing comments and
//! makes the crate deny `clippy::undocumented_unsafe_blocks`. A reason belongs to one operation. Code
//! that no [`Rule`] covers is an error, so an alef update cannot add unsafe code that nobody has read.
//!
//! The C ABI and Dart crates are not covered. The WebAssembly crate has no unsafe code.

use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use anyhow::{Context as _, Result, ensure};
use std::path::Path;

/// The reason why one unsafe operation is sound.
struct Rule {
    /// Text of the block, or of the `impl` up to its body, with single spaces.
    code: &'static str,
    /// The comment, without the `SAFETY:` marker.
    reason: &'static str,
}

const fn rule(code: &'static str, reason: &'static str) -> Rule {
    Rule { code, reason }
}

/// The Rust sources of one binding.
struct BindingCrate {
    lib: &'static str,
    rules: &'static [Rule],
}

/// The attribute that rejects unsafe code without a comment. It is in the source, not in
/// `[crates.cargo_lints]` of `alef.toml`, because that table applies to every binding crate.
const DENY: &str = "#![deny(clippy::undocumented_unsafe_blocks)]\n";

/// The start of the first lint attribute that alef writes into each `lib.rs`.
const FIRST_ALLOW: &str = "#![allow(";

const MARKER: &str = "SAFETY:";

const JNI: BindingCrate = BindingCrate {
    lib: "crates/spikard-jni/src/lib.rs",
    rules: &[rule(
        "JObject::from_raw(env, self.0)",
        "the caller guarantees that `env` belongs to the JVM of the reference and that the reference is alive.",
    )],
};

const NODE_VALUE: &str = "the caller passes a valid `env` and a value that belongs to it.";

const NODE: BindingCrate = BindingCrate {
    lib: "crates/spikard-node/src/lib.rs",
    rules: &[
        rule(
            "impl Sync for HandlerBridge",
            "`ThreadsafeFunction`, the only field, may be called from several threads at the same time.",
        ),
        rule("unknown.cast()", "the check above found a JavaScript number."),
        rule("from_napi_value(env, ", NODE_VALUE),
        rule("to_napi_value(env, ", NODE_VALUE),
    ],
};

const PYTHON: BindingCrate = BindingCrate {
    lib: "crates/spikard-py/src/lib.rs",
    rules: &[rule(
        "impl Sync for PyHandlerBridge",
        "`Py` is `Sync`, and the bridge uses the callable only while it is attached to the interpreter.",
    )],
};

const PHP: BindingCrate = BindingCrate {
    lib: "crates/spikard-php/src/lib.rs",
    rules: &[],
};

const RUBY_OWNED: &str =
    "the type holds no Ruby value but a cache, which is empty until a Ruby object owns and marks it.";

const RUBY: BindingCrate = BindingCrate {
    lib: "packages/ruby/ext/spikard_rb/src/lib.rs",
    rules: &[
        rule(
            "Ruby::get_unchecked()",
            "only code that a Ruby method calls with the GVL held reaches this line.",
        ),
        rule("impl IntoValueFromNative for ", RUBY_OWNED),
        rule("impl TryConvertOwned for ", RUBY_OWNED),
        rule(
            "impl Sync for RbHandlerBridge",
            "`Opaque` is `Sync`, and only a thread that holds the GVL can read the value in it.",
        ),
        rule(
            "impl Sync for RubyProcCallState",
            "the thread that made the state waits while the callback uses it.",
        ),
        rule(
            "impl Sync for RunState",
            "the thread that made the state waits while the callback uses it.",
        ),
    ],
};

const ELIXIR: BindingCrate = BindingCrate {
    lib: "packages/elixir/native/spikard_nif/src/lib.rs",
    rules: &[rule(
        "impl Sync for ElixirHandlerBridge",
        "a `LocalPid` is a plain process identifier that belongs to no NIF environment.",
    )],
};

const SWIFT: BindingCrate = BindingCrate {
    lib: "packages/swift/rust/src/lib.rs",
    rules: &[
        rule(
            "&*builder",
            "Swift passes the address of a `RouteBuilder` that it keeps alive during this call.",
        ),
        rule(
            "impl Send for SwiftCCallbackHandler",
            "the caller that registers the route keeps `ctx` alive as long as the app, for use on any thread.",
        ),
        rule(
            "impl Sync for SwiftCCallbackHandler",
            "the caller that registers the route passes a callback that may run on several threads at once.",
        ),
        rule(
            "CStr::from_ptr(resp_ptr",
            "the callback returned a pointer that is not null, so it points to a NUL-terminated string.",
        ),
        rule(
            "libc::free(resp_ptr",
            "the callback allocates the string for `free` and keeps no pointer to it.",
        ),
    ],
};

/// The binding crate of `language`, if this module covers it.
const fn binding_crate(language: Language) -> Option<&'static BindingCrate> {
    match language {
        Language::Jni => Some(&JNI),
        Language::Node => Some(&NODE),
        Language::Python => Some(&PYTHON),
        Language::Php => Some(&PHP),
        Language::Ruby => Some(&RUBY),
        Language::Elixir => Some(&ELIXIR),
        Language::Swift => Some(&SWIFT),
        _ => None,
    }
}

/// Document the unsafe code of the binding crate of `language` and deny undocumented unsafe code in it.
///
/// Call this after every other rewrite of the Rust sources. Does nothing for a language without a
/// covered crate.
///
/// # Errors
///
/// Returns an error if `lib.rs` is missing or has no lint attribute, or if no rule covers an
/// undocumented block.
pub fn document(language: Language, files: &mut [GeneratedFile]) -> Result<()> {
    let Some(binding) = binding_crate(language) else {
        return Ok(());
    };
    let lib = Path::new(binding.lib);
    let mut libraries = 0;
    for file in files
        .iter_mut()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "rs"))
    {
        file.content =
            document_source(&file.content, binding.rules).with_context(|| file.path.display().to_string())?;
        if file.path == lib {
            let start = file
                .content
                .find(FIRST_ALLOW)
                .with_context(|| format!("{}: no {FIRST_ALLOW:?} to put the lint before", binding.lib))?;
            file.content.insert_str(start, DENY);
            libraries += 1;
        }
    }
    ensure!(
        libraries == 1,
        "{}: generated {libraries} times, expected once",
        binding.lib
    );
    Ok(())
}

/// Add a comment above each unsafe block or `unsafe impl` that has none right above its line.
fn document_source(source: &str, rules: &[Rule]) -> Result<String> {
    let mut out = String::with_capacity(source.len());
    let mut documented = false;
    let mut rest = source;
    for line in source.split_inclusive('\n') {
        let code = line.trim_start();
        if code.starts_with("//") {
            documented |= code.contains(MARKER);
            out.push_str(line);
        } else if code.starts_with("#[") {
            out.push_str(line);
        } else {
            document_line(line, rest, documented, rules, &mut out)?;
            documented = false;
        }
        rest = &rest[line.len()..];
    }
    Ok(out)
}

/// Append `line` to `out` with its missing comments. `rest` is the source from the start of `line`.
fn document_line(line: &str, rest: &str, mut documented: bool, rules: &[Rule], out: &mut String) -> Result<()> {
    let indent = &line[..line.len() - line.trim_start().len()];
    let code = line.split("//").next().unwrap_or(line);
    let mut copied = 0;
    for (start, _) in code.match_indices("unsafe") {
        if code[..start].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
            continue;
        }
        let Some(item) = unsafe_item(&rest[start..]) else {
            continue;
        };
        if std::mem::take(&mut documented) {
            continue;
        }
        let reason = rules
            .iter()
            .find(|rule| item.contains(rule.code))
            .map(|rule| rule.reason)
            .with_context(|| format!("no reason why this unsafe code is sound: {item:?}; add one to emit/safety.rs"))?;
        if copied == 0 && starts_statement(&code[..start]) {
            out.extend([indent, "// ", MARKER, " ", reason, "\n"]);
            continue;
        }
        // rustfmt may move an argument to a line of its own, so the comment goes right before it.
        let split = start - usize::from(code[..start].ends_with('&'));
        out.push_str(line[copied..split].trim_end());
        out.extend(["\n", indent, "// ", MARKER, " ", reason, "\n", indent]);
        copied = split;
    }
    out.push_str(&line[copied..]);
    Ok(())
}

/// Whether `before`, the text of a line up to `unsafe`, stays on the line of `unsafe` when formatted.
/// clippy also accepts a comment above a `let` whose value rustfmt moves to the next line.
fn starts_statement(before: &str) -> bool {
    let before = before.trim();
    let binding = before.ends_with('=')
        && !before.contains(';')
        && ["let ", "if let ", "while let "]
            .iter()
            .any(|start| before.starts_with(start));
    binding || matches!(before, "" | "match" | "return")
}

/// The content of the unsafe block, or the head of the `unsafe impl`, that `source` starts with.
/// `None` for an `unsafe fn`, an `unsafe extern` and an `unsafe(..)` attribute.
fn unsafe_item(source: &str) -> Option<String> {
    let item = source.strip_prefix("unsafe")?.trim_start();
    let text = if item.starts_with('{') {
        block_content(item)
    } else if item
        .strip_prefix("impl")?
        .starts_with(|c: char| c.is_whitespace() || c == '<')
    {
        item.split('{').next().unwrap_or(item)
    } else {
        return None;
    };
    Some(text.split_whitespace().collect::<Vec<_>>().join(" "))
}

/// The text between the brace that `block` starts with and the one that closes it.
fn block_content(block: &str) -> &str {
    let mut depth = 0_usize;
    for (position, character) in block.char_indices() {
        match character {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return &block[1..position];
                }
            }
            _ => {}
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::{BindingCrate, DENY, MARKER, binding_crate, document, document_source, rule};
    use crate::emit::service_api::{crate_config, render_named, surface_with_route};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use std::path::PathBuf;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    /// The committed sources with the number of unsafe blocks and impls that a crate has at least.
    const COMMITTED: &[(Language, &str, usize)] = &[
        (Language::Node, include_str!("../../../spikard-node/src/lib.rs"), 10),
        (Language::Node, include_str!("../../../spikard-node/src/service.rs"), 3),
        (Language::Python, include_str!("../../../spikard-py/src/lib.rs"), 0),
        (Language::Python, include_str!("../../../spikard-py/src/service.rs"), 2),
        (Language::Php, include_str!("../../../spikard-php/src/lib.rs"), 2),
        (
            Language::Ruby,
            include_str!("../../../../packages/ruby/ext/spikard_rb/src/lib.rs"),
            100,
        ),
        (
            Language::Ruby,
            include_str!("../../../../packages/ruby/ext/spikard_rb/src/service.rs"),
            8,
        ),
        (
            Language::Elixir,
            include_str!("../../../../packages/elixir/native/spikard_nif/src/lib.rs"),
            0,
        ),
        (
            Language::Elixir,
            include_str!("../../../../packages/elixir/native/spikard_nif/src/service.rs"),
            2,
        ),
        (
            Language::Swift,
            include_str!("../../../../packages/swift/rust/src/lib.rs"),
            0,
        ),
        (
            Language::Swift,
            include_str!("../../../../packages/swift/rust/src/extern_callbacks.rs"),
            6,
        ),
    ];

    fn crate_for(language: Language) -> &'static BindingCrate {
        binding_crate(language).unwrap()
    }

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    /// Without rules, only a source with a comment on every unsafe block and impl passes.
    fn assert_documented(source: &str) {
        assert_eq!(document_source(source, &[]).unwrap(), source);
    }

    #[test]
    fn a_comment_goes_above_the_statement_or_before_the_argument() {
        let rules = [rule("read()", "it is valid.")];
        for (source, expected) in [
            (
                "    let a = unsafe { read() };\n",
                "    // SAFETY: it is valid.\n    let a = unsafe { read() };\n",
            ),
            (
                "if let Ok(a) = unsafe {\n    read()\n} {\n",
                "// SAFETY: it is valid.\nif let Ok(a) = unsafe {\n    read()\n} {\n",
            ),
            (
                "    f(a, unsafe { read() }.b());\n",
                "    f(a,\n    // SAFETY: it is valid.\n    unsafe { read() }.b());\n",
            ),
            (
                "f(&unsafe { read() }, unsafe { read() })",
                "f(\n// SAFETY: it is valid.\n&unsafe { read() },\n// SAFETY: it is valid.\nunsafe { read() })",
            ),
            (
                "let a = 1; let b = unsafe { read() };\n",
                "let a = 1; let b =\n// SAFETY: it is valid.\nunsafe { read() };\n",
            ),
        ] {
            let documented = document_source(source, &rules).unwrap();
            assert_eq!(documented, expected);
            assert_documented(&documented);
        }
    }

    #[test]
    fn one_comment_covers_one_impl() {
        let rules = [rule("impl Sync for A", "it has no state.")];
        let documented = document_source(
            "// SAFETY: known.\nunsafe impl Send for A {}\nunsafe impl Sync for A {}\n",
            &rules,
        )
        .unwrap();
        assert_eq!(
            documented,
            "// SAFETY: known.\nunsafe impl Send for A {}\n// SAFETY: it has no state.\nunsafe impl Sync for A {}\n"
        );
    }

    #[test]
    fn documented_code_and_other_uses_of_the_word_do_not_change() {
        assert_documented("// SAFETY: a long\n// reason.\n#[allow(dead_code)]\nlet a = unsafe { read() };\n");
        assert_documented(
            "#[unsafe(no_mangle)]\npub unsafe extern \"C\" fn a() {}\nunsafe fn b() {}\n// unsafe { c() }\n\
             let not_unsafe = 1; // unsafe { d() }\n",
        );
    }

    #[test]
    fn a_comment_above_other_code_does_not_count() {
        for source in [
            "// SAFETY: known.\nlet a = 1;\nlet b = unsafe { read() };\n",
            "// SAFETY: known.\n\nlet b = unsafe { read() };\n",
            "let a = 1; // SAFETY: known.\n// More text.\nlet b = unsafe { read() };\n",
        ] {
            assert!(document_source(source, &[]).is_err(), "{source}");
        }
    }

    #[test]
    fn unsafe_code_without_a_reason_is_an_error() {
        let lib = crate_for(Language::Php).lib;
        let mut files = [file(lib, "#![allow(dead_code)]\nlet a = unsafe { launch(\"{}\") };\n")];
        let error = format!("{:#}", document(Language::Php, &mut files).unwrap_err());
        assert!(error.starts_with(lib), "{error}");
        assert!(error.contains(r#""launch(\"{}\")""#), "{error}");
    }

    #[test]
    fn the_library_denies_undocumented_unsafe_code() {
        for language in [
            Language::Jni,
            Language::Node,
            Language::Python,
            Language::Php,
            Language::Ruby,
            Language::Elixir,
            Language::Swift,
        ] {
            let lib = crate_for(language).lib;
            let source = "// header\n#![allow(dead_code)]\n#![allow(unsafe_code)]\n";
            let mut files = [
                file(lib, source),
                file("other.rs", ""),
                file("a.toml", "unsafe { b() }"),
            ];
            document(language, &mut files).unwrap();
            assert_eq!(
                files[0].content,
                format!("// header\n{DENY}#![allow(dead_code)]\n#![allow(unsafe_code)]\n")
            );
            assert_eq!(files[1].content, "");
            assert_eq!(files[2].content, "unsafe { b() }");

            assert!(document(language, &mut []).is_err());
            assert!(document(language, &mut [file(lib, "// header\n")]).is_err());
        }
    }

    #[test]
    fn a_language_without_a_covered_crate_is_left_alone() {
        document(Language::Go, &mut []).unwrap();
    }

    #[test]
    fn every_unsafe_block_of_the_committed_crates_has_a_reason() {
        for (language, source, at_least) in COMMITTED {
            let documented = document_source(source, crate_for(*language).rules)
                .unwrap_or_else(|error| panic!("{language}: {error:#}"));
            assert_documented(&documented);
            let comments = documented.matches(MARKER).count();
            assert!(comments >= *at_least, "{language}: only {comments} comments");
        }
    }

    #[test]
    fn every_unsafe_block_of_the_service_glue_has_a_reason() {
        let api = surface_with_route();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        for (language, bridge, at_least) in [
            (Language::Node, "HandlerBridge", 3),
            (Language::Python, "PyHandlerBridge", 2),
            (Language::Ruby, "RbHandlerBridge", 12),
            (Language::Elixir, "ElixirHandlerBridge", 2),
        ] {
            let service = render_named(&api, language, &config, "service.rs").unwrap();
            let documented = document_source(&service.content, crate_for(language).rules)
                .unwrap_or_else(|error| panic!("{language}: {error:#}"));
            assert_documented(&documented);

            let sync = format!("unsafe impl Sync for {bridge} {{}}");
            let lines: Vec<&str> = documented.lines().collect();
            let position = lines
                .iter()
                .position(|line| *line == sync)
                .unwrap_or_else(|| panic!("{language}: alef rendered no {sync:?}"));
            assert!(
                lines[position - 1].starts_with("// SAFETY: "),
                "{language}: no comment above {sync:?}"
            );
            let comments = documented.matches(MARKER).count();
            assert!(comments >= at_least, "{language}: only {comments} comments");
        }
    }
}
