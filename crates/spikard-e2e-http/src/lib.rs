//! spikard-e2e-http — alef extension that owns spikard's HTTP e2e test generation.
//!
//! This crate holds the HTTP-specific e2e code generation (the shared HTTP test
//! client driver, per-language HTTP test renderers, app harnesses, the Rust
//! mock-server source emission, and the HTTP fixture interpretation) that
//! previously lived in alef core. It plugs into alef via the generic
//! [`alef::Extension::emit_e2e`] hook, so alef itself stays library-agnostic.
//!
//! Registered by `spikard-alef` alongside `spikard-alef-ext::HttpExtension`.
//!
//! The per-language renderers are staged verbatim from alef's e2e codegen, which
//! follows a less strict lint baseline than spikard's workspace pedantic/nursery
//! deny. Rather than rewrite the ports (which must stay byte-faithful to alef),
//! pedantic/nursery are allowed crate-wide here.
#![allow(clippy::pedantic, clippy::nursery)]
#![allow(clippy::if_same_then_else)]

use alef::{E2eConfig, EnumDef, Extension, FixtureGroup, GeneratedFile, ResolvedCrateConfig, TypeDef};
use anyhow::Result;

pub mod behaviour;
pub mod bench;
pub mod capability;
#[allow(dead_code)]
pub mod driver;
pub mod error;
#[cfg(test)]
mod graphql_fixtures;
pub mod harness;
#[allow(dead_code)]
pub mod lang;
pub mod middleware;
pub mod mutation;
pub mod request;
#[allow(dead_code)]
pub mod streaming;

/// Alef extension that emits spikard's HTTP e2e test suites.
#[derive(Debug, Default, Clone, Copy)]
pub struct E2eHttpExtension;

impl E2eHttpExtension {
    /// Create a new extension instance.
    #[must_use]
    pub const fn new() -> Self {
        Self
    }
}

impl Extension for E2eHttpExtension {
    fn name(&self) -> &'static str {
        "spikard-e2e-http"
    }

    fn emit_e2e(
        &self,
        groups: &[FixtureGroup],
        e2e_config: &E2eConfig,
        config: &ResolvedCrateConfig,
        language: &str,
        _type_defs: &[TypeDef],
        _enums: &[EnumDef],
    ) -> Result<Vec<GeneratedFile>> {
        match language {
            "csharp" => lang::csharp::emit(groups, e2e_config),
            "dart" => lang::dart::emit(groups, e2e_config, config),
            "go" => lang::go::emit(groups, e2e_config, config),
            "java" => lang::java::emit(groups, e2e_config, config),
            "kotlin" => lang::kotlin::emit(groups, e2e_config, config),
            "node" => emit_node(groups, e2e_config),
            "python" => emit_python(groups, e2e_config),
            "php" => lang::php::emit(groups, e2e_config),
            "ruby" => lang::ruby::emit(groups, e2e_config, config),
            "elixir" => lang::elixir::emit(groups, e2e_config, config),
            "swift" => lang::swift::emit(groups, e2e_config, config),
            bench::EMITTED_WITH => Ok(bench::emit(e2e_config)?),
            other if capability::Gaps::load()?.is_contract_suite(other) => Ok(vec![]),
            other => Err(error::HarnessError::UnknownLanguage(other.to_owned()).into()),
        }
    }
}

/// Emit Python's server-pattern files: `app_harness.py` (SUT-as-server) and
/// the server-pattern `conftest.py` that spawns it. Gated identically to
/// alef's prior emission: HTTP fixtures present and a harness import configured.
fn emit_python(groups: &[FixtureGroup], e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>> {
    use std::path::PathBuf;

    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }

    let routes = harness::routes("python", groups, e2e_config)?;
    let base = PathBuf::from(e2e_config.effective_output()).join("python");
    Ok(vec![
        GeneratedFile {
            path: base.join("app_harness.py"),
            content: lang::python::render_app_harness(e2e_config, &routes),
            generated_header: true,
        },
        GeneratedFile {
            path: base.join("conftest.py"),
            content: lang::python::render_conftest_server(e2e_config),
            generated_header: true,
        },
    ])
}

/// Emit node's server-pattern files: the `app_harness.mjs` (SUT-as-server) and
/// the server-pattern `globalSetup.ts` that spawns it. Gated identically to
/// alef's prior emission: HTTP fixtures present and a harness import configured.
fn emit_node(groups: &[FixtureGroup], e2e_config: &E2eConfig) -> Result<Vec<GeneratedFile>> {
    use std::path::PathBuf;

    let has_http = groups.iter().flat_map(|g| g.fixtures.iter()).any(|f| f.http.is_some());
    if !has_http || e2e_config.harness.imports.is_empty() {
        return Ok(vec![]);
    }

    let routes = harness::routes("node", groups, e2e_config)?;
    let base = PathBuf::from(e2e_config.effective_output()).join("node");
    Ok(vec![
        GeneratedFile {
            path: base.join("app_harness.mjs"),
            content: lang::node::render_app_harness(e2e_config, &routes),
            generated_header: true,
        },
        GeneratedFile {
            path: base.join("globalSetup.ts"),
            content: lang::node::render_global_setup_server(),
            generated_header: true,
        },
    ])
}
