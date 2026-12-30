# gRPC Error Handling

!!! warning "Rust-only preview"
    gRPC is a preview in the Rust crates only, behind the Cargo feature `unstable-grpc`, and the
    [stability policy](../concepts/versioning.md#exemptions) does not cover it. No language binding has gRPC handlers.

A gRPC method reports its result with a status code. In Rust, a `GrpcHandler` returns a `tonic::Status` for a
failed call, and a message stream can end with one. The client gets its code and its message.

--8<-- "snippets/grpc/common/status_codes_table.md"

## Choose a code

- Use `INVALID_ARGUMENT` when the request itself is wrong, and `FAILED_PRECONDITION` when it is valid but the
  system is not in a state to run it.
- Use `UNAUTHENTICATED` when credentials are missing or invalid, and `PERMISSION_DENIED` when the caller is known
  but may not do this.
- Use `UNAVAILABLE` for a failure the client can retry.
- Keep internal details out of the message. The client sees it.
