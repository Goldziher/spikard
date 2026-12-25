//! Elixir (rustler) emission for HTTP extension: lifecycle hooks, error types.

use crate::config::HttpExtensionConfig;
use crate::ir::ErrorTypeDef;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn prefixed_module(module_prefix: &str, module: &str) -> String {
    if module_prefix.is_empty() {
        module.to_owned()
    } else {
        format!("{module_prefix}.{module}")
    }
}

fn emit_error_types(types: &[ErrorTypeDef], module_prefix: &str) -> String {
    if types.is_empty() {
        return String::new();
    }

    let error_module = prefixed_module(module_prefix, "Errors");
    let mut out = format!("defmodule {error_module} do\n");
    out.push_str("  @moduledoc \"\"\"\n");
    out.push_str("  Generated exception types.\n");
    out.push_str("  \"\"\"\n\n");

    for error_type in types {
        let exception_name = &error_type.name;
        let status_code = error_type.http_status.as_u16();
        let doc = if error_type.doc.is_empty() {
            format!("Exception for {}.", error_type.name.to_lowercase())
        } else {
            error_type.doc.clone()
        };

        let escaped_doc = doc.replace('"', "\\\"");
        let _ = writeln!(out, "  defmodule {exception_name} do");
        let _ = writeln!(out, "    @moduledoc \"{escaped_doc}\"");
        out.push_str("    defexception [:message, :status_code, :problem_details]\n\n");
        let _ = writeln!(
            out,
            "    def new(message, status_code \\\\ {status_code}, problem_details \\\\ nil) do"
        );
        out.push_str("      %__MODULE__{\n");
        out.push_str("        message: message,\n");
        out.push_str("        status_code: status_code,\n");
        out.push_str("        problem_details: problem_details\n");
        out.push_str("      }\n");
        out.push_str("    end\n");
        out.push_str("  end\n\n");
    }

    out.push_str("end\n\n");
    out
}

fn module_prefix(api: &ApiSurface) -> String {
    let mut chars = api.crate_name.chars();
    chars
        .next()
        .map_or_else(String::new, |first| first.to_uppercase().to_string() + chars.as_str())
}

/// Anchor and replacement that add the NIF source directory to a scaffolded lint configuration.
struct LintScope {
    path: &'static str,
    anchor: &'static str,
    replacement: &'static str,
}

/// `service.ex` is generated beside the Rust sources in `native/spikard_nif/src`, which the
/// scaffolded `mix format` and Credo configurations do not cover.
const NIF_SOURCE_LINT_SCOPES: &[LintScope] = &[
    LintScope {
        path: "packages/elixir/.formatter.exs",
        anchor: r#""{config,lib,test}/**/*.{ex,exs}""#,
        replacement: r#""{config,lib,test}/**/*.{ex,exs}", "native/spikard_nif/src/**/*.ex""#,
    },
    LintScope {
        path: "packages/elixir/.credo.exs",
        anchor: "          \"lib/\",\n",
        replacement: "          \"lib/\",\n          \"native/spikard_nif/src/\",\n",
    },
];

/// Extend the scaffolded `.formatter.exs` and `.credo.exs` to the NIF source directory.
///
/// Neither file carries an alef marker, so alef never overwrites the committed copies. This
/// rewrite covers files that are recreated; keep the two in step. Idempotent.
pub fn wire_nif_source_lint_scope(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        for scope in NIF_SOURCE_LINT_SCOPES {
            if file.path == Path::new(scope.path) && !file.content.contains(scope.replacement) {
                file.content = file.content.replacen(scope.anchor, scope.replacement, 1);
            }
        }
    }
}

/// Rewrite the Elixir bindings.
///
/// Makes no change yet. `files` holds the Rust `lib.rs` and what [`emit`] adds. alef writes
/// `service.rs`, `service.ex` and `native.ex` in later stages that call no transform hook, and a NIF
/// whose arity `native.ex` does not declare fails to load.
///
/// # Errors
///
/// Never fails; always returns `Ok(())`.
pub const fn transform(_files: &mut [GeneratedFile]) -> Result<()> {
    Ok(())
}

/// Emit Elixir HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(...)`.
pub fn emit(api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let mut files = Vec::new();
    let prefix = module_prefix(api);

    let _ = &cfg.lifecycle_hooks;

    let errors_content = emit_error_types(&cfg.error_types, &prefix);
    if !errors_content.is_empty() {
        files.push(GeneratedFile {
            path: PathBuf::from("packages/elixir/lib/errors.ex"),
            content: errors_content,
            generated_header: true,
        });
    }

    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::wire_nif_source_lint_scope;
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    const COMMITTED_FORMATTER: &str = include_str!("../../../../packages/elixir/.formatter.exs");
    const COMMITTED_CREDO: &str = include_str!("../../../../packages/elixir/.credo.exs");

    /// `.formatter.exs` as alef 1.0.3 scaffolds it.
    const STOCK_FORMATTER: &str = r#"[
  import_deps: [:rustler],
  inputs: ["{mix,.formatter}.exs", "{config,lib,test}/**/*.{ex,exs}"],
  line_length: 140
]
"#;

    fn wire(path: &str, content: &str) -> String {
        let mut files = vec![GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        }];
        wire_nif_source_lint_scope(&mut files);
        files.remove(0).content
    }

    #[test]
    fn stock_formatter_is_rewritten_to_the_committed_file() {
        assert_eq!(
            wire("packages/elixir/.formatter.exs", STOCK_FORMATTER),
            COMMITTED_FORMATTER
        );
    }

    #[test]
    fn credo_scope_gains_the_nif_source_directory() {
        let nif_entry = "          \"native/spikard_nif/src/\",\n";
        let stock = COMMITTED_CREDO.replace(nif_entry, "");
        assert_ne!(stock, COMMITTED_CREDO, "the committed file must list the NIF sources");
        assert_eq!(wire("packages/elixir/.credo.exs", &stock), COMMITTED_CREDO);
    }

    #[test]
    fn extended_files_are_left_unchanged() {
        assert_eq!(
            wire("packages/elixir/.formatter.exs", COMMITTED_FORMATTER),
            COMMITTED_FORMATTER
        );
        assert_eq!(wire("packages/elixir/.credo.exs", COMMITTED_CREDO), COMMITTED_CREDO);
    }
}
