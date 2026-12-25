//! Command-line interface for creating Spikard projects and generating code from schemas.
//!
//! # Cargo features
//!
//! | Feature | Default | Effect |
//! | --- | --- | --- |
//! | `mcp` | yes | the `mcp` module and command, over stdio |
//! | `mcp-http` | no | the streamable HTTP transport for the MCP server; enables `mcp` |
//! | `all` | no | `mcp` and `mcp-http` |

#![allow(clippy::all, clippy::pedantic, clippy::nursery)]
#![allow(warnings)]

pub mod app;
pub mod cli;
pub mod codegen;
pub mod init;
#[cfg(feature = "mcp")]
pub mod mcp;
