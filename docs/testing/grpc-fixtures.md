# gRPC tests and fixtures

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, behind the Cargo feature `unstable-grpc`, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers, so
    none has a gRPC server test.

## Tests of the server

`crates/spikard-http/tests/grpc_server_integration.rs` starts the built-in server on a free port and calls it with the
client of [tonic](https://docs.rs/tonic). This is the evidence that gRPC works. It covers:

- a call of each mode: unary, server streaming, client streaming and bidirectional, with its messages and a failure. The
  test counts the modes, and fails if one is left out
- a stream that fails after its first messages, a method that does not exist, a call without credentials and a method
  that exceeds its deadline
- a call that is in progress when the server stops
- the stream limit and the keep-alive settings of the HTTP/2 connection
- an HTTP/1.1 route on the same port, and a server without a gRPC service, which refuses HTTP/2

Run it with the other tests of the feature:

```bash
mise run rust:test:grpc
```

`mise run rust:test` builds without the feature and does not run these tests. The CI job for the coverage of the Rust
crates turns the feature on.

## What a client receives

| Case | Response |
| --- | --- |
| The call succeeds | HTTP 200, the messages, then `grpc-status: 0` in the trailers |
| The call fails before its response starts | HTTP 200 without a body, with `grpc-status` and `grpc-message` in the headers |
| A stream fails later | The messages so far, then the status in the trailers |

A step of the server that refuses a call answers in the same way:

| Refusal | HTTP status of a route | gRPC status |
| --- | --- | --- |
| Missing or invalid credentials | 401 | `UNAUTHENTICATED` (16) |
| Not permitted | 403 | `PERMISSION_DENIED` (7) |
| No response in time | 408 | `DEADLINE_EXCEEDED` (4) |
| Body or message over the limit | 413 | `RESOURCE_EXHAUSTED` (8) |
| Rate limit exceeded | 429 | `RESOURCE_EXHAUSTED` (8) |
| Unhandled failure | 500 | `INTERNAL` (13) |

A path that names no registered method gets `UNIMPLEMENTED` (12).

## Fixtures

Two sets of files describe gRPC cases. Neither one drives a gRPC server today, so do not cite them as proof that gRPC
works.

| Files | Use |
| --- | --- |
| `fixtures/grpc.json` | alef generates suites under `e2e/<lang>/` from it. They do not call a gRPC method. |
| `testing_data/protobuf/` | Reference data. No test reads the files. |

The files in `testing_data/protobuf/streaming/` follow `schema.json` in the same directory: a Protocol Buffers
definition, the service and the method, the messages of the request, and the expected messages or status. The
directories `server`, `client`, `bidirectional` and `errors` hold the cases.

## Add a test

1. Add the case to `crates/spikard-http/tests/grpc_server_integration.rs`. The client passes the bytes of a message on, so
   the test needs no `.proto` file.
2. Test a rule for the bytes on the wire, such as an invalid frame, beside the code in `crates/spikard-http/src/grpc/`.
3. Run `mise run rust:test:grpc`.

## Related

- [ADR 0037](../adr/0037-scope-the-streaming-and-rpc-protocols-for-v1-0-0.md) makes gRPC a preview and this test its gate.
- [ADR 0012](../adr/0012-grpc-testing-infrastructure.md) describes the plan before that.
