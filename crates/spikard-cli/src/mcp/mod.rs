//! Model Context Protocol server for Spikard's codegen-first workflows.

mod contract;
mod roots;
mod server;

pub use server::{McpServerError, SpikardMcp, start_mcp_server};

#[cfg(feature = "mcp-http")]
pub use server::start_mcp_server_http;
