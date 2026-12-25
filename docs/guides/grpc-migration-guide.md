# gRPC Migration Guide

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, behind the Cargo feature `unstable-grpc`, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.

A Rust application can serve REST routes and gRPC methods on one port. An application in another language keeps its REST
routes on Spikard and needs a separate server for the gRPC methods.

## Prepare a REST service for gRPC

1. Move business logic out of the route handlers, so that a gRPC method can call the same code.
2. Describe the service in a `.proto` file, and put a version in its package name, such as `user.v1`.
3. Generate the message types with [`spikard generate protobuf`](./grpc-getting-started.md).
4. In Rust, [register the service](./grpc-getting-started.md#4-serve-the-methods-from-rust) on the `App` that has the REST
   routes. In another language, serve the methods with its gRPC library on a second port, and route traffic to the two
   ports with a proxy that supports HTTP/2, such as Envoy.

REST clients need no change at any step.
