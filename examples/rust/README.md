# Rust examples

Small applications that use the public API of the `spikard` crate. They are the binaries of one workspace member,
`spikard-examples`; each directory holds the program (`main.rs`), its tests (`test.rs`) and a README with the command to
run it and the expected output.

| Topic | Shows |
| --- | --- |
| [hello-world](hello-world/) | A route that returns JSON |
| [validation](validation/) | A request body checked against a Rust type |
| [auth](auth/) | JWT, role and API key checks per route |
| [lifecycle-hooks](lifecycle-hooks/) | Hooks before and after the handler |
| [dependency-injection](dependency-injection/) | A shared value and a per-request factory |
| [sse](sse/) | A stream of server-sent events |
| [websocket](websocket/) | A WebSocket endpoint with JSON messages |
| [openapi](openapi/) | A project that `spikard generate openapi` wrote, with its own handler |
| [asyncapi](asyncapi/) | A project that `spikard generate asyncapi` wrote, with its own handler |
| [error-handling](error-handling/) | RFC 9457 problem details |
| [testing](testing/) | Tests in process and over a socket |
| [background](background/) | Work that goes on after the response, and a test that waits for it |
| [grpc](grpc/) | A gRPC method, a preview behind the feature `unstable-grpc` |

Test all of them with `mise run examples:rust`. To copy an example into your own project, take the dependencies it
imports from `Cargo.toml` in this directory. `StatusCode` and the header types come from `axum`, because the `spikard`
crate does not re-export them. For the typed schema methods, they implement `spikard::Schema` with `spikard::impl_schema!`.

## Not covered yet

| Topic | Why | Tracking issue |
| --- | --- | --- |
| Agent tool server | The crate cannot serve routes as MCP tools yet | [#361](https://github.com/Goldziher/spikard/issues/361), [#372](https://github.com/Goldziher/spikard/issues/372) |
