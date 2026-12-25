//! Command-line interface for creating Spikard projects and generating code from schemas.
//!
//! # Cargo features
//!
//! | Feature | Default | Effect |
//! | --- | --- | --- |
//! | `mcp` | yes | the `mcp` module and command, over stdio |
//! | `mcp-http` | yes | the streamable HTTP transport for the MCP server; enables `mcp` |
//! | `all` | no | `mcp` and `mcp-http` |

#![cfg_attr(
    not(test),
    deny(
        clippy::expect_used,
        clippy::panic,
        clippy::print_stderr,
        clippy::print_stdout,
        clippy::unreachable,
        clippy::unwrap_used
    )
)]

pub mod cli;
#[allow(
    clippy::match_same_arms,
    clippy::unused_self,
    reason = "the generators map one type per line, and share the shape of their methods across languages"
)]
pub mod codegen;
pub mod coordinates;
pub mod doctor;
#[allow(
    clippy::unused_self,
    reason = "the scaffolders share the shape of their methods across languages"
)]
pub mod init;
#[cfg(feature = "mcp")]
pub mod mcp;
pub mod operations;
mod output;
#[doc(hidden)]
pub mod repository_tools;
mod transaction;
pub mod workspace;

/// Environment variable that holds the bearer token of the HTTP transport of the MCP server.
pub(crate) const MCP_TOKEN_VARIABLE: &str = "SPIKARD_MCP_TOKEN";

// The quality gates need the language toolchains of this repository. They are test support shared
// with the integration tests, which name this crate `spikard_cli`.
#[cfg(test)]
extern crate self as spikard_cli;
#[cfg(test)]
#[path = "../tests/support/quality.rs"]
mod quality;
