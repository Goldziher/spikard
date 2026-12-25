# gRPC Migration Guide

!!! warning "Preview"
    No package can serve a gRPC method yet. `spikard-http` exports the `GrpcHandler` trait, but no public
    function registers a handler with a server, and the language bindings export only `GrpcConfig`.
    [#199](https://github.com/Goldziher/spikard/issues/199) tracks how the packages label the preview.

Keep REST routes on Spikard, and serve gRPC methods from a separate server for now.

## Prepare a REST service for gRPC

1. Move business logic out of the route handlers, so that a gRPC method can call the same code.
2. Describe the service in a `.proto` file, and put a version in its package name, such as `user.v1`.
3. Generate the message types with [`spikard generate protobuf`](./grpc-getting-started.md).
4. Serve the methods with the gRPC library of your language on its own port.
5. Route traffic to the two ports with a proxy that supports HTTP/2, such as Envoy.

REST clients need no change at any step.
