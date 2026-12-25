//! Zig emission for the HTTP extension: the `App` server API.
//!
//! alef writes its own `App` to `spikard_service.zig`. That file does not compile, because it uses
//! `RouteBuilder` without an import, and it takes C callbacks and returns C status codes. alef writes
//! it in a stage that calls no extension hook, so it cannot be changed here. No other file imports
//! it. The `App` that users get is in `app.zig`, which this module adds.

use super::rewrite::replace_exactly;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::{Path, PathBuf};

const MODULE_ROOT: &str = "packages/zig/src/spikard.zig";
const APP_FILE: &str = "packages/zig/src/app.zig";
const APP_SOURCE: &str = include_str!("../templates/zig/app.zig.jinja");

const APP_EXPORT: &str = "\n/// An HTTP server.\npub const App = @import(\"app.zig\").App;\n";

/// `app.zig` calls this function to keep the message of a failed call.
const PRIVATE_CAPTURE: &str = "\nfn _capture_error_message() void {";
const PUBLIC_CAPTURE: &str = "\npub fn _capture_error_message() void {";

/// Emit `app.zig`.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(_api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    Ok(vec![GeneratedFile {
        path: PathBuf::from(APP_FILE),
        content: APP_SOURCE.to_owned(),
        generated_header: true,
    }])
}

/// Export `App` from the module root.
///
/// # Errors
///
/// Returns an error if the module root is missing, or if it does not define the error capture
/// function exactly once.
pub fn transform(files: &mut [GeneratedFile]) -> Result<()> {
    let root = Path::new(MODULE_ROOT);
    replace_exactly(files, root, PRIVATE_CAPTURE, PUBLIC_CAPTURE, 1)?;
    for file in files.iter_mut().filter(|file| file.path == root) {
        file.content.push_str(APP_EXPORT);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{APP_FILE, APP_SOURCE, MODULE_ROOT, emit, transform};
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;
    use std::path::{Path, PathBuf};

    const EXAMPLE: &str = include_str!("../../../../packages/zig/examples/example.zig");
    const SNIPPET: &str = include_str!("../../../../docs/snippets/zig/hello_route.md");

    fn module_root(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(MODULE_ROOT),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    #[test]
    fn the_module_root_exports_the_app() {
        let mut files = vec![module_root(
            "const x = 1;\nfn _capture_error_message() void {}\nfn f() void {\n    _capture_error_message();\n}\n",
        )];
        files.extend(emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap());
        transform(&mut files).unwrap();

        assert_eq!(
            files[0].content,
            "const x = 1;\npub fn _capture_error_message() void {}\nfn f() void {\n    _capture_error_message();\n}\n\
             \n/// An HTTP server.\npub const App = @import(\"app.zig\").App;\n"
        );
        assert_eq!(files[1].path, Path::new(APP_FILE));
    }

    #[test]
    fn a_module_root_without_the_error_capture_is_an_error() {
        let mut files = vec![module_root("const x = 1;\n")];
        assert!(transform(&mut files).is_err());
        assert_eq!(files[0].content, "const x = 1;\n");
    }

    #[test]
    fn no_app_method_returns_a_c_status_or_takes_a_c_callback() {
        let methods: Vec<_> = APP_SOURCE.lines().filter(|line| line.contains("self: *App")).collect();
        assert_eq!(methods.len(), 14, "deinit, config, route, nine verbs, run and register");
        for method in methods {
            assert!(!method.contains("c_int"), "{method}");
            assert!(!method.contains("callconv"), "{method}");
            assert!(
                method.contains(") Error!void {") || method.contains("fn deinit("),
                "{method}"
            );
        }
    }

    /// `zig build test` compiles the example, so the documentation compiles as long as they are equal.
    #[test]
    fn the_documentation_snippet_is_the_example() {
        assert_eq!(SNIPPET, format!("```zig\n{EXAMPLE}```\n"));
    }
}
