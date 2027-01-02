//! The MCP endpoint of an application, and the Model Context Protocol revision that Spikard supports.
//!
//! [ADR 0031](https://github.com/Goldziher/spikard/blob/main/docs/adr/0031-expose-every-spikard-app-to-agents-through-mcp-and-tool-schemas.md)
//! pins it, [ADR 0049](https://github.com/Goldziher/spikard/blob/main/docs/adr/0049-serve-only-the-newest-mcp-protocol-revision.md)
//! leaves every earlier revision out, and the
//! [stability policy](https://goldziher.github.io/spikard/concepts/versioning/#mcp-protocol-revision) says when it
//! changes.
//!
//! With the feature `mcp`, [`McpConfig`] mounts the routes that have tool metadata as MCP tools.

use serde::{Deserialize, Serialize};

#[cfg(all(feature = "mcp", not(target_arch = "wasm32")))]
mod call;
#[cfg(all(feature = "mcp", not(target_arch = "wasm32")))]
mod endpoint;

#[cfg(all(feature = "mcp", not(target_arch = "wasm32")))]
pub(crate) use endpoint::McpServer;

/// The MCP protocol revision that Spikard supports. It is the only one: a client of an earlier revision is refused.
///
/// A release that adopts a newer revision is at least a minor release.
pub const PROTOCOL_REVISION: &str = "2026-07-28";

/// The MCP endpoint of an application, over the streamable HTTP transport.
///
/// It needs the cargo feature `mcp`. Each route with tool metadata is a tool. The endpoint is a route itself, so the
/// credentials, rate limit and other settings of the server apply to it, and the settings of a route apply again to
/// each call of its tool. To change a setting, take the default and set the field.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct McpConfig {
    /// Serve the endpoint (default: true)
    pub enabled: bool,
    /// Path of the endpoint (default: "/mcp")
    pub endpoint_path: String,
    /// Name that the server gives to a client (default: the crate name)
    pub server_name: String,
    /// Version that the server gives to a client (default: the version of `spikard-http`)
    pub server_version: String,
}

impl Default for McpConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            endpoint_path: "/mcp".to_string(),
            server_name: "spikard".to_string(),
            server_version: env!("CARGO_PKG_VERSION").to_string(),
        }
    }
}
