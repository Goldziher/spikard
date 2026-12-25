# gRPC Fixtures

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers, and
    no package can serve a gRPC method yet. No fixture on this page shows that a gRPC call works.

Two sets of files in the repository describe gRPC calls.

## HTTP fixtures

`fixtures/grpc.json` holds the fixtures of the `grpc` category, from which alef generates the suites under `e2e/`. Their
requests are HTTP POST requests with the content type `application/grpc` and a JSON body. They check how a server
answers those headers, not how it decodes a Protobuf message. The
[support matrix](../reference/support-matrix.md#test-results) shows the result of each suite.

## Protobuf fixtures

`testing_data/protobuf/` holds descriptions of gRPC calls: unary calls at the top, and streaming calls below `streaming/` in
`server/`, `client/`, `bidirectional/` and `errors/`. No test reads these files today.

A streaming file follows `testing_data/protobuf/streaming/schema.json`. The schema requires these fields:

| Field | Content |
| --- | --- |
| `name`, `description` | What the case shows |
| `category` | `server_streaming`, `client_streaming`, `bidirectional_streaming` or `error` |
| `protobuf` | The package, the messages with their fields, and the services with their methods |
| `handler` | The service and the method to call, with an optional `timeout_ms` |
| `request` | The metadata, and one message or a stream of messages |
| `expected_response` | The status code, with one message, a stream of messages or an error |
| `tags` | Words to select cases by |

[ADR 0012](../adr/0012-grpc-testing-infrastructure.md) describes the tests these files were written for, and
[ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) asks for integration tests over the built-in
server before the preview is advertised.
