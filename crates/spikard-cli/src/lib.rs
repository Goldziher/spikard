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
// ~keep Style lints of the string-building generators. Remove them with those generators (#325).
#[allow(
    clippy::assigning_clones,
    clippy::branches_sharing_code,
    clippy::fn_params_excessive_bools,
    clippy::format_collect,
    clippy::format_push_string,
    clippy::items_after_statements,
    clippy::match_wildcard_for_single_variants,
    clippy::missing_errors_doc,
    clippy::needless_collect,
    clippy::option_if_let_else,
    clippy::struct_excessive_bools,
    clippy::trivially_copy_pass_by_ref,
    clippy::unnecessary_wraps,
    clippy::useless_let_if_seq,
    reason = "templates replace the generators that build their output with strings"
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
