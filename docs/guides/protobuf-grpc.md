# Protobuf/gRPC Guide

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.
    The Rust side is not complete either: `spikard-http` exports the `GrpcHandler` trait, but no public function
    registers a handler with a server, so no package can serve a gRPC method yet.

This guide covers proto3 syntax, type mapping and code generation.

## Why gRPC and Protobuf?

**Protocol Buffers** provide type safety, a compact binary encoding, cross-language code generation, and schema evolution support.

**gRPC** adds HTTP/2 multiplexing, four streaming modes, standardized error codes, and metadata support.

## Part 1: Proto3 Syntax

### Basic Service Definition

--8<-- "snippets/grpc/proto/user_service_basic.md"

**Key concepts**:

1. **`syntax = "proto3"`**: Required (Spikard only supports proto3)
2. **`package`**: Namespace for types (use versioning: `v1`, `v2`)
3. **Field numbers**: Unique identifiers (1-536870911) that must never change
4. **Field labels**: `optional`, `repeated`, or none

### Imports

An import is searched in the directory of the schema and then in each `--include` directory. The `google/protobuf/*.proto` files need no `--include`. An import that does not exist stops the generation. An import path cannot contain `..`.

### Maps, Oneofs and Nested Types

- A `map<K, V>` field becomes the dictionary type of the language.
- Each member of a `oneof` becomes an optional field. In every language except Elixir, its comment names the `oneof`. The generated code does not check that at most one member is set.
- A nested type is generated at the top level and named after the messages around it: `Order.Line` becomes `OrderLine`.
- The generated file also holds the messages and enums of imported files. Two of them with the same generated name are an error.

### Scalar Types

--8<-- "snippets/grpc/common/proto_scalar_types.md"

### Enums

```protobuf
enum UserStatus {
  USER_STATUS_UNSPECIFIED = 0;  // Always have a zero value
  ACTIVE = 1;
  INACTIVE = 2;
  SUSPENDED = 3;
}
```

**Best practices**: Always include a zero-value, use UPPER_SNAKE_CASE, prefix values with enum name.

### Service Definitions

```protobuf
service UserService {
  // Unary RPC
  rpc GetUser(GetUserRequest) returns (User) {}

  // Server streaming
  rpc ListUsers(ListUsersRequest) returns (stream User) {}

  // Client streaming
  rpc CreateUsers(stream CreateUserRequest) returns (CreateUsersResponse) {}

  // Bidirectional streaming
  rpc Chat(stream ChatMessage) returns (stream ChatMessage) {}
}
```

## Part 2: Type Mapping

--8<-- "snippets/grpc/common/type_mapping_table.md"

## Part 3: Code Generation

### Installation

```bash
brew install goldziher/tap/spikard
```

[Installation](../getting-started/installation.md#cli) lists the other ways.

### Generate Code

```bash
spikard generate protobuf user_service.proto --lang typescript --out ./generated
```

## Part 4: Status Codes

--8<-- "snippets/grpc/common/status_codes_table.md"

## Part 5: Best Practices

### Project Structure

```text
project/
+-- proto/
|   +-- user/v1/
|   |   +-- user.proto
|   |   +-- user_service.proto
|   +-- common/v1/
|       +-- types.proto
+-- generated/
    +-- python/
    +-- typescript/
    +-- ruby/
```

### Schema Evolution

1. **Use packages with versioning**: `package company.user.v1;`
2. **Reserve deleted field numbers**: `reserved 2, 15, 9 to 11;`
3. **Document everything**: Add comments to services and fields
4. **Design for evolution**: Wrapper responses allow adding metadata later

## Next Steps

- [Getting Started with gRPC](./grpc-getting-started.md)
- [ADR 0010](../adr/0010-protobuf-grpc-code-generation.md) - Implementation details
- [Proto3 Language Guide](https://protobuf.dev/programming-guides/proto3/)
- [gRPC Core Concepts](https://grpc.io/docs/what-is-grpc/core-concepts/)
