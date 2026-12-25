---
status: accepted
date: 2026-12-24
decision-makers: ["Project maintainers"]
amends: ["0009"]
---

# Adopt one handler contract and one RFC 9457 error model

## Context and Problem Statement

The `Handler` trait and `RequestData` are the boundary every binding implements, and they cannot evolve. `RequestData` is an all-public struct whose shape changes with the `di` feature; a second, differently typed `spikard_core::RequestData` is converted on every request; the handler wrappers forward only some of the trait's capability methods. Across the boundary the body travels as a JSON array of integers, responses are JSON only, and the C ABI callback is a synchronous string-to-string function with no cancellation, no context destructor and no way to stop the server. Each binding exposes two `App` classes and a different handler signature. Errors leave the server in at least five shapes; a handler exception becomes a 500 carrying the raw exception text; validation failures are 422 in the core while the project rules say 400. What is the single contract for handlers and errors?

## Decision Drivers

- Adding a request field or a capability must not break a binding.
- Bytes and streams must cross the boundary without a JSON detour, which is also the largest per-request cost found in the audit.
- An agent correcting its own request needs one machine-readable error shape with stable codes.
- One public `App` per language, with the same concepts under idiomatic names.

## Considered Options

- A versioned request and response envelope with typed bodies, async completion and one problem type
- Keep the JSON-string envelope and document it
- Per-binding native contracts

## Decision Outcome

Chosen option: "A versioned request and response envelope with typed bodies, async completion and one problem type", because it is the only option that lets the contract grow and carry bytes and streams.

### Handler contract

- One `RequestData` type, in `spikard-core`, `#[non_exhaustive]`, with private fields and accessors. Optional parts (headers, cookies, parsed body, raw body, claims, dependencies) are requested through a capability set that every wrapper forwards unchanged. The authenticated identity is exposed through a typed accessor.
- The body crosses the boundary as bytes with a content type. The parsed JSON value is available on request, built directly as host objects in Tier 1 bindings.
- A handler returns a response whose body is one of: JSON value, bytes, text, a byte stream or an SSE event stream. Returning a plain host value means a 200 JSON response.
- Handlers may be async in every Tier 1 binding.
- Each binding exports exactly one `App`. Route registration, the handler signature and the response type follow one cross-binding specification, with idiomatic naming, generated from `alef.toml`.

### Concurrency

- The core owns one multi-threaded Tokio runtime per process, created by the server. Bindings never create a second runtime and never block a runtime worker on host code.
- Python: async handlers run on one asyncio loop in a dedicated thread; sync handlers run on a bounded thread pool. The GIL is released while Rust works.
- Node: handlers run on the main event loop through a thread-safe function; a returned Promise completes the request.
- Ruby: handlers run with the GVL on a bounded pool; the server runs without the GVL.
- Elixir: each request runs in a supervised task; no process is shared between requests of one route; replies have a timeout.
- PHP: one request at a time per process; scaling is by processes, which the deployment guide states.
- Go, Java, C#: the completion callback lets the host use goroutines, virtual threads and tasks.
- A server is one process. Running several processes is the host's or the supervisor's job and is documented per language.

### C ABI contract

- Handlers complete through a completion callback, so a host can answer asynchronously; the request carries a cancellation token.
- Every registered context has a destructor and a documented lifetime that ends after the server stops.
- The ABI exports start, a non-blocking stop, the bound address and `spikard_abi_version()` (ADR 0027).
- Requests and responses are `#[repr(C)]` views over bytes, not JSON strings. Error codes are specific, and every failure sets the last-error message.

### Error model

- Every error response, from any layer and any transport that has a body, is `application/problem+json` (RFC 9457) with `type`, `title`, `status`, `detail`, plus `code` (a stable machine identifier from a published registry) and `errors` for validation details.
- Status mapping: malformed syntax is 400; a well-formed request that fails schema validation is 422; missing or invalid credentials 401; denied 403; unknown route 404; body too large 413; timeout 408 or 504; rate limit 429 with `Retry-After`; unhandled failure 500.
- A 500 never contains exception text, paths or a panic message. The detail goes to the request span; the response carries the request ID.
- Each Tier 1 binding ships an exception hierarchy that maps to problems (for example a not-found error to 404), and a way to raise a custom problem. An unknown exception is a 500.
- Inside the Rust crates errors are `thiserror` enums; no `(StatusCode, String)` tuples and no content sniffing.

This record amends ADR 0009 (the panic response becomes a problem response) and replaces the status mapping in the project rules, which is updated to match.

### Consequences

- Good, because the wire contract can gain fields and body kinds without a major release.
- Good, because 100 KB bodies stop costing a 100,000-element array in Python and Node.
- Good, because Go, Java and C# become able to run async handlers and stop the server, which Tier 2 requires.
- Bad, because every binding's handler bridge and the alef service templates are rewritten.
- Bad, because clients that parsed the old error shapes break; the migration note lists each old shape.

### Confirmation

A contract fixture category drives each body kind and each error code that a binding's feature set includes through every Tier 1 and Tier 2 real-binding e2e suite (ADR 0034); stream and event bodies are Tier 1 only. A test asserts that every non-2xx response in the suite parses as a problem with a registered `code`. A C smoke test in `crates/spikard-ffi` registers a handler, completes it asynchronously, stops the server and checks the destructor ran.

## Pros and Cons of the Options

### A versioned request and response envelope with typed bodies, async completion and one problem type

- Good, because it removes the JSON detour and the frozen struct at once.
- Bad, because it is the largest single change before 1.0.

### Keep the JSON-string envelope and document it

- Good, because no binding changes.
- Bad, because bytes, streams, async C ABI handlers and shutdown stay impossible.

### Per-binding native contracts

- Good, because each binding could be optimal.
- Bad, because behaviour would diverge, which is what the shared core exists to prevent.

## More Information

- ADR 0009 (amended), ADR 0027, ADR 0028, ADR 0034.
- [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457).
- Tracking epics: [#146](https://github.com/Goldziher/spikard/issues/146), [#213](https://github.com/Goldziher/spikard/issues/213), [#214](https://github.com/Goldziher/spikard/issues/214).
