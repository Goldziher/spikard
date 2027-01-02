# Getting Started with gRPC

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, behind the Cargo feature `unstable-grpc`, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.

Write a `.proto` file, generate typed messages from it, and serve its methods from a Rust application.

## 1. Install the tools

```bash
brew install goldziher/tap/spikard
```

[Installation](../getting-started/installation.md#cli) lists the other ways.

## 2. Write a .proto file

Create `user_service.proto`:

--8<-- "snippets/grpc/proto/userservice.md"

## 3. Generate code

```bash
spikard generate protobuf user_service.proto --lang python --out ./generated
```

`--lang` picks the target language, and `--target messages` leaves the service classes out.

## 4. Serve the methods from Rust

Turn on the preview feature, and add `tonic` for the status and metadata types:

```bash
cargo add {{ package.rust }} --features unstable-grpc
cargo add tonic@0.14 prost@0.14
cargo add tokio --features macros,rt-multi-thread
```

1. Implement `GrpcHandler` from `spikard::grpc`. A handler receives and returns the bytes of a message. The types that
   `spikard generate protobuf` writes for Rust do not read or write that format, so use a library such as
   [prost](https://docs.rs/prost) for it.
2. Create the service with `GrpcService::new("userservice.UserService")`. The name includes the package of the `.proto`
   file. Add each method with `method("GetUser", RpcMode::Unary, handler)`.
3. Pass the service and a `GrpcConfig` to `App::grpc_service`, and start the `App` as usual. Its REST routes stay on the
   same port.

The [gRPC example](https://github.com/Goldziher/spikard/tree/main/examples/rust/grpc) serves `GetUser` of the file above.
Its messages are in `messages.rs`:

--8<-- "snippets/rust/grpc/messages.md"

The handler:

--8<-- "snippets/rust/grpc/handler.md"

The application:

--8<-- "snippets/rust/grpc/app.md"

`RpcMode` selects the function of the handler that answers a call:

| `RpcMode` | Function | Request | Response |
| --- | --- | --- | --- |
| `Unary` | `call` | One message | One message |
| `ServerStreaming` | `call_server_stream` | One message | A stream |
| `ClientStreaming` | `call_client_stream` | A stream | One message |
| `BidirectionalStreaming` | `call_bidi_stream` | A stream | A stream |

The settings and hooks of the server also apply to gRPC calls, authentication and rate limits included. `GrpcConfig` adds
limits for messages, streams and calls. Its `max_concurrent_streams` and keep-alive settings belong to the connection, so
every service of an application needs the same values there.

The [server test](https://github.com/Goldziher/spikard/blob/main/crates/spikard-http/tests/grpc_server_integration.rs) has
a handler for all four modes and a `tonic` client that calls it.

## Next steps

- [Protobuf & gRPC](./protobuf-grpc.md): proto3 syntax and type mapping
- [gRPC status codes](./grpc-error-handling.md)
