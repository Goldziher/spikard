# Getting Started with gRPC

!!! warning "Preview"
    No package can serve a gRPC method yet. `spikard-http` exports the `GrpcHandler` trait, but no public
    function registers a handler with a server, and the language bindings export only `GrpcConfig`.
    [#199](https://github.com/Goldziher/spikard/issues/199) tracks how the packages label the preview.

What works today is code generation: write a `.proto` file and generate typed messages from it.

## 1. Install the tools

```bash
cargo install {{ package.cli }}
```

## 2. Write a .proto file

Create `user_service.proto`:

--8<-- "snippets/grpc/proto/userservice.md"

## 3. Generate code

```bash
spikard generate protobuf user_service.proto --lang python --output ./generated/user_service.py
```

`--lang` picks the target language, and `--target messages` leaves the service classes out.

## Next steps

- [Protobuf & gRPC](./protobuf-grpc.md): proto3 syntax and type mapping
- [gRPC status codes](./grpc-error-handling.md)
