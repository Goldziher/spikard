# Getting Started with gRPC

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.
    The Rust side is not complete either: `spikard-http` exports the `GrpcHandler` trait, but no public function
    registers a handler with a server, so no package can serve a gRPC method yet.

What works today is code generation: write a `.proto` file and generate typed messages from it.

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

## Next steps

- [Protobuf & gRPC](./protobuf-grpc.md): proto3 syntax and type mapping
- [gRPC status codes](./grpc-error-handling.md)
