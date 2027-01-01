//! Per-language HTTP e2e test generators.
//!
//! Each submodule holds the HTTP-producing codegen for one language target,
//! staged verbatim from alef core. Generic (non-HTTP) scaffolding stays in alef.

pub mod csharp;
pub mod dart;
pub mod elixir;
pub mod go;
pub mod java;
pub mod kotlin;
pub mod node;
pub mod php;
pub mod python;
pub mod ruby;
pub mod swift;
