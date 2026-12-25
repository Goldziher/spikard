# gRPC Migration Guide

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.
    The Rust side is not complete either: `spikard-http` exports the `GrpcHandler` trait, but no public function
    registers a handler with a server, so no package can serve a gRPC method yet.

Keep REST routes on Spikard, and serve gRPC methods from a separate server for now.

## Prepare a REST service for gRPC

1. Move business logic out of the route handlers, so that a gRPC method can call the same code.
2. Describe the service in a `.proto` file, and put a version in its package name, such as `user.v1`.
3. Generate the message types with [`spikard generate protobuf`](./grpc-getting-started.md).
4. Serve the methods with the gRPC library of your language on its own port.
5. Route traffic to the two ports with a proxy that supports HTTP/2, such as Envoy.

REST clients need no change at any step.
