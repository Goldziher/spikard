//! The documentation names the MCP revision of the code.

use spikard_http::mcp::PROTOCOL_REVISION;

const STABILITY_POLICY: &str = include_str!("../../../docs/concepts/versioning.md");
const MCP_SERVER_PAGE: &str = include_str!("../../../docs/mcp.md");

#[test]
fn the_stability_policy_names_the_supported_revision() {
    // A checkout may have CRLF line endings. ~keep
    let policy = STABILITY_POLICY.replace("\r\n", "\n");
    let section = policy
        .split_once("\n## MCP protocol revision\n")
        .map(|(_, rest)| rest.split_once("\n## ").map_or(rest, |(section, _)| section))
        .expect("the stability policy has an MCP section");

    let statement = format!("The supported revision is `{PROTOCOL_REVISION}`.");
    assert!(
        section.contains(&statement),
        "the MCP section does not say: {statement}"
    );
}

#[test]
fn the_mcp_server_page_names_the_supported_revision() {
    let statement = format!("The server supports MCP revision `{PROTOCOL_REVISION}` and no other.");
    assert!(
        MCP_SERVER_PAGE.contains(&statement),
        "docs/mcp.md does not say: {statement}"
    );
}
