---
status: accepted
date: 2027-01-01
decision-makers: ["Project maintainers"]
amends: ["0031"]
---

# Serve only the newest MCP protocol revision

## Context and Problem Statement

ADR 0031 pins MCP revision 2026-07-28, and leaves open whether the handshake of the previous revision is also served.
`spikard mcp` is built on `rmcp`, which by default serves every earlier revision with their `initialize` handshake.
Which revisions do the MCP servers of Spikard answer?

## Decision Drivers

- Revision 2026-07-28 replaced the handshake and its sessions with self-contained requests, so the two are two
  protocols to test and secure.
- 1.0 fixes what a later release may remove.
- The MCP specification allows a server to support earlier revisions and does not require it.

## Considered Options

- Serve only the newest supported revision
- Also serve the earlier revisions, without a guarantee
- Also serve the previous revision for one release

## Decision Outcome

Chosen option: "Serve only the newest supported revision", because each revision served is a surface that has to work,
and there is no released stable version whose clients depend on the earlier ones.

- `spikard mcp` serves revision 2026-07-28 only, over stdio and HTTP. An `initialize` request and every other revision
  get the unsupported protocol version error, `-32022`, which names the supported one.
- The MCP endpoint of applications ([#361](https://github.com/Goldziher/spikard/issues/361)) serves no handshake of a
  previous revision either. This settles what ADR 0031 left to an amendment.
- A release that adopts a newer revision serves that one instead of the old one.

### Consequences

- Good, because there is one lifecycle, without sessions, to implement and to test.
- Bad, because a client that speaks only an earlier revision cannot use Spikard until it is updated.
- Bad, because adopting a newer revision cuts off every client that has not moved to it.
- Bad, because a server of this revision sends no requests, so `spikard mcp` asks for the roots of a client in the
  result of a tool call, and can no longer refuse to start over stdio without a project root.

### Confirmation

Tests of `spikard-cli` send `initialize` and each earlier revision over stdio and HTTP and expect error `-32022`, and
serve 2026-07-28. One of them holds the served list equal to `spikard_http::mcp::PROTOCOL_REVISION`.

## Pros and Cons of the Options

### Serve only the newest supported revision

- Good, because the tests cover all that is served.
- Bad, because it refuses clients that work today.

### Also serve the earlier revisions, without a guarantee

- Good, because every client can connect.
- Bad, because users depend on what works, whatever the policy promises, and removing it later breaks them.

### Also serve the previous revision for one release

- Good, because clients get time to update.
- Bad, because it adds the session handling to the application endpoint for a protocol that is already superseded.

## More Information

- [MCP versioning and compatibility](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning).
- ADR 0031, ADR 0033.
