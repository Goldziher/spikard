---
status: proposed
date: 2026-12-24
decision-makers: ["Project maintainers"]
---

# Expose every Spikard app to agents through MCP and tool schemas

## Context and Problem Statement

Spikard wants to be a toolkit people reach for when building services that agents call. Today its only agent-facing piece is a development tool: the CLI's MCP server, which generates code. Nothing in `spikard`, `spikard-http` or `spikard-core` lets an application serve agents. Yet the runtime already holds what an agent protocol needs: typed routes with JSON Schemas for parameters, bodies and responses, a JSON-RPC dispatcher, SSE streaming, auth, and one problem format. What does the runtime provide so that a Spikard service is callable by agents without a second framework?

## Decision Drivers

- The tool description must come from the same route metadata that drives validation and OpenAPI, so it cannot drift.
- Agent calls must pass through the same pipeline as HTTP calls (ADR 0028).
- It must work from every Tier 1 binding with one configuration switch, because the handlers are already registered.
- The Model Context Protocol is the interoperability target, and it is still revised, so the exposure must be small and pinned.

## Considered Options

- A core agent surface: opted-in routes served as MCP tools over streamable HTTP
- The same surface as a preview crate outside the stability policy
- Generate a separate MCP server project from the OpenAPI document
- Document how to pair Spikard with an external MCP library per language

## Decision Outcome

Chosen option: "A core agent surface: opted-in routes served as MCP tools over streamable HTTP", because it reuses the route metadata and pipeline the runtime already has and reaches every binding at once. Its protocol details stay behind one pinned revision.

What ships at 1.0:

- **Tool metadata on routes.** A route opts in with a tool name, a description and optional annotations (read-only, destructive, idempotent). Nothing is exposed by default.
- **Input schema.** A tool's input is always a JSON object with up to four properties, `path`, `query`, `headers` and `body`, each holding that part's schema, so parameters with the same name in different parts cannot collide and a non-object body needs no wrapping rule. Headers that carry credentials are never part of the input schema. A route may declare a flattened mapping instead when its names are unique.
- **Output schema.** The output schema is the schema of the route's success response; when that is not an object it is wrapped in an object with a single `result` property, so clients of older revisions can consume it.
- **Endpoint.** `ServerConfig.mcp` mounts a Model Context Protocol server on the application over the streamable HTTP transport of revision 2026-07-28, the revision current when this record was written. It implements that revision's discovery, tool listing and tool call methods; a tool call is mapped to a request and run through the route's pipeline from rate limiting inward. Whether the previous revision's handshake is also served is decided at implementation from client support at that time and recorded in an amendment. MCP has no batching, so the endpoint does not reuse JSON-RPC batch dispatch.
- **Results.** A success returns structured content validated against the output schema. A problem response (ADR 0029) becomes a tool error whose content is the problem document, so the caller can correct its input. Streaming handlers report progress on the response stream.
- **Authorization.** The caller of the MCP endpoint authenticates like any HTTP caller, and the identity established at the endpoint is the identity each tool call's route authorizes. With JWT auth configured, the endpoint serves OAuth protected-resource metadata (RFC 9728) and validates the token audience, which requires the JWKS support of ADR 0030. `Origin` is validated.
- **Export.** `spikard tools export` writes the tool list as MCP tool definitions from the same source.

Kept out of 1.0: serving over stdio, MCP resources and prompts, exports in the tool formats of individual model providers, acting as an MCP client, and agent-to-agent protocols. Each can follow in a minor release.

A new protocol revision is adopted in a minor release; the pinned revision is stated in the docs and returned by the endpoint.

### Consequences

- Good, because a typed HTTP service becomes an agent tool server by setting one option, in every Tier 1 language.
- Good, because tool schemas, validation and OpenAPI share one source.
- Good, because the nested input shape is unambiguous for any route.
- Bad, because it ties a stable feature to a protocol that changed substantially between its last two revisions; the pinned revision and conformance tests bound that risk, and a breaking protocol change may force a Spikard major release for this surface.
- Bad, because it depends on ADR 0028, ADR 0037 and the JWKS support of ADR 0030 landing first.
- Bad, because the nested input shape is more verbose for models than a flat one.

### Confirmation

An `mcp` fixture category drives discovery, tool listing and tool calls (success, validation failure, authentication failure, streaming) through the Rust suite and every Tier 1 real-binding e2e suite (ADR 0034). The endpoint passes the protocol's conformance checks for the pinned revision in CI. A test asserts that each part of a tool's input schema equals the schema the validator uses for that part of the route, and that a call's arguments reach the handler unchanged.

## Pros and Cons of the Options

### A core agent surface: opted-in routes served as MCP tools over streamable HTTP

- Good, because one implementation serves every binding and cannot drift from validation.
- Bad, because the core takes on protocol maintenance under a stability promise.

### The same surface as a preview crate outside the stability policy

- Good, because protocol churn cannot force a major release.
- Bad, because the feature that most distinguishes Spikard for agent-facing services would not carry the 1.0 guarantee; it remains the fallback if the protocol changes again before the release candidate.

### Generate a separate MCP server project from the OpenAPI document

- Good, because the runtime stays unchanged.
- Bad, because the generated project duplicates auth and validation and goes stale when routes change.

### Document how to pair Spikard with an external MCP library per language

- Good, because it costs only documentation.
- Bad, because it gives no reason to choose Spikard for agent-facing services.

## More Information

- ADR 0028, ADR 0029, ADR 0030, ADR 0033 (the development MCP server is a separate surface), ADR 0037.
- [Model Context Protocol specification](https://modelcontextprotocol.io/specification).
- Tracking epic: [#322](https://github.com/Goldziher/spikard/issues/322).
