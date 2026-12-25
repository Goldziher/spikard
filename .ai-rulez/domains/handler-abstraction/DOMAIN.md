---
type: Concept
title: Handler Abstraction
x-ai-rulez:
  kind: domain
  id: handler-abstraction
---

# Handler Abstraction

`Handler` in `crates/spikard-http/src/handler_trait.rs` lets the Rust server call code in any language.

## Contract today

```rust
pub type HandlerResult = Result<Response<Body>, spikard_http::Error>;

pub trait Handler: Send + Sync {
    fn call(
        &self,
        request: Request<Body>,
        request_data: RequestData,
    ) -> Pin<Box<dyn Future<Output = HandlerResult> + Send + '_>>;
}
```

The server renders the error as an RFC 9457 problem with a registered `code`. It logs the cause of a 500 and never sends it to the client.

The trait also has provided methods, such as `prefers_raw_json_body` and `wants_headers`, that tell the server which parts of the request to build. A wrapper must forward them to the handler it wraps.

`RequestData` holds path, query, validated and raw query parameters, the parsed and raw body, headers, cookies, method and path, plus resolved dependencies. Its maps are behind `Arc`.

## Wrappers

- `ValidatingHandler` (`src/server/handler.rs`) validates parameters and body. A schema failure is a 422 problem response.
- `DependencyInjectingHandler` (`src/di_handler.rs`) resolves dependencies, attaches them to `RequestData` and cleans up afterwards.
- `execute_with_lifecycle_hooks` (`src/server/lifecycle_execution.rs`) runs the hooks around the call.

## Bindings

Each server binding has a generated bridge that implements `Handler`: `src/service_configured.rs` in `crates/spikard-py`, `crates/spikard-node`, `crates/spikard-php`, `crates/spikard-ffi` and `packages/elixir/native/spikard_nif`, and `src/service_glue/` in `packages/ruby/ext/spikard_rb`. Requests and responses cross as JSON. The templates are in `crates/spikard-alef-ext` and alef.

## v1.0.0 design

ADR 0029 replaces this contract: one `RequestData` in `spikard-core` with accessors, bodies as bytes with a content type, stream and event responses, async completion with cancellation and destructors in the C ABI, one `App` per binding, and one RFC 9457 error model with stable codes. New code must not add another request type, error shape or handler signature.
