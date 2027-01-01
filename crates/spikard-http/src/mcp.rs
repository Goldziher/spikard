//! The Model Context Protocol revision that Spikard supports.
//!
//! [ADR 0031](https://github.com/Goldziher/spikard/blob/main/docs/adr/0031-expose-every-spikard-app-to-agents-through-mcp-and-tool-schemas.md)
//! pins it, [ADR 0049](https://github.com/Goldziher/spikard/blob/main/docs/adr/0049-serve-only-the-newest-mcp-protocol-revision.md)
//! leaves every earlier revision out, and the
//! [stability policy](https://goldziher.github.io/spikard/concepts/versioning/#mcp-protocol-revision) says when it
//! changes. This crate serves no MCP endpoint yet.

/// The MCP protocol revision that Spikard supports. It is the only one: a client of an earlier revision is refused.
///
/// A release that adopts a newer revision is at least a minor release.
pub const PROTOCOL_REVISION: &str = "2026-07-28";
