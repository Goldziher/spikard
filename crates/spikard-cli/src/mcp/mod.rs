//! Model Context Protocol server for Spikard's codegen-first workflows.

mod address;
mod contract;
#[cfg(feature = "mcp-http")]
mod http;
mod roots;
mod server;

pub use address::{ListenAddress, NonLoopbackHost};
pub use server::{McpServerError, SpikardMcp, start_mcp_server};

#[cfg(feature = "mcp-http")]
pub use http::{BearerToken, TokenError, start_mcp_server_http};
