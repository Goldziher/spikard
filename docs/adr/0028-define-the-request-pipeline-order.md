---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
supersedes: ["0002", "0005"]
---

# Define the request pipeline order

## Context and Problem Statement

ADR 0002 fixes a middleware order and ADR 0005 fixes hook semantics, and the server no longer matches either: the order in the code differs from the record, ADR 0002 cites files that do not exist, `pre_validation` and `pre_handler` hooks both run before validation, hooks see an empty body and their request changes are discarded, a body that takes longer than one second to arrive is rejected by a hard-coded timeout, and `shutdown_timeout` is never read. The router is assembled from several route sources: user routes, static files, generated documentation endpoints, JSON-RPC, WebSocket and SSE routes, and attached routers. What is the request pipeline at 1.0, and how is it kept identical across those sources?

## Decision Drivers

- One documented order, identical for every route source and transport.
- The order must be a property of the build function that a test can read back, not of statement order.
- Hook phases must mean what their names say.

## Considered Options

- Two-phase build: register every route, then apply one ordered stack
- Keep incremental layering and document the resulting order
- Move every cross-cutting concern into the handler wrapper

## Decision Outcome

Chosen option: "Two-phase build: register every route, then apply one ordered stack", because it makes the order and its coverage structural.

The router is built in two phases. Phase one registers every route from every source into one table. Phase two applies the stack once. Nothing is added to the router after phase two.

Connection-level settings, outside the stack: the header-read timeout and connection limits.

The stack, outermost first:

1. Panic shield, producing a problem response (ADR 0029).
2. Request ID, then the request span (ADR 0038).
3. CORS, so that every later rejection carries CORS headers and preflight requests are answered here.
4. Time-to-response-headers timeout; streams are then governed by an idle timeout (ADR 0030).
5. Body size limit on the request stream.
6. Rate limit.
7. `on_request` hooks.
8. Authentication, then authorization.
9. Request decompression with its own limit on the decompressed size; response compression.
10. Body read and content-type handling.
11. `pre_validation` hooks, request validation, `pre_handler` hooks.
12. Dependency resolution, then the handler.
13. Response validation, `on_response` hooks; `on_error` hooks on any failure from step 7 inward.

Rules that follow from it:

- Server-level hooks run on every route. Hooks receive the request including its body where the phase has read it, and their changes to the request reach the handler.
- A per-route setting overrides the global setting for that route at the same position; it does not add a second, differently placed layer.
- Routes meant to be reachable without credentials (documentation endpoints, health endpoints, static files) are named in an explicit `public_routes` list.
- Each JSON-RPC call, and each item of a batch, passes through steps 6, 8 and 11 to 13 of the route it maps to; steps 1 to 5 apply once to the carrying HTTP request (ADR 0037).
- A route served from a precomputed response is an optimisation of step 12 only.
- Shutdown: the server exposes a programmatic stop handle, stops accepting, drains in-flight requests and the background runtime for `shutdown_timeout`, then aborts. Signal handling is optional and off when the server is embedded in a host that owns signals.
- The library reads no environment variables and no configuration files; configuration arrives through `ServerConfig` only.

This record supersedes ADR 0002 and ADR 0005 when it is accepted.

### Consequences

- Good, because one list describes every route.
- Good, because hook phases match their names and hooks can change the request.
- Bad, because hooks and middleware that depended on the previous order change behaviour; the migration note lists the differences.
- Bad, because the router builder is rewritten.

### Confirmation

A route-family test builds a server with every global setting enabled, then asserts for one route of each source that each stage runs; the test enumerates the sources from the registration table and fails if a source has no case. An order test registers a recording hook at every phase and compares the trace to the list above. Shutdown has an integration test that holds a request open across the stop call.

## Pros and Cons of the Options

### Two-phase build: register every route, then apply one ordered stack

- Good, because order and coverage are structural.
- Bad, because the builder is rewritten.

### Keep incremental layering and document the resulting order

- Good, because the change is small.
- Bad, because the order then depends on where each new route source is inserted.

### Move every cross-cutting concern into the handler wrapper

- Good, because one code path serves every transport.
- Bad, because it gives up tower's layers, which ADR 0002 chose for good reasons, and static files and upgrades have no handler wrapper.

## More Information

- ADR 0002 and ADR 0005 (to be superseded), ADR 0029, ADR 0030, ADR 0037.
- Tracking epic: [#146](https://github.com/Goldziher/spikard/issues/146).
