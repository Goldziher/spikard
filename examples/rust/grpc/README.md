# gRPC

The method `GetUser` of the service `userservice.UserService`. gRPC is a preview behind the Cargo feature
`unstable-grpc`, which `../Cargo.toml` turns on, and it can change in any release. `messages.rs` holds the messages,
written with [prost](https://docs.rs/prost), so the example needs no `protoc`.

Run it from the repository root:

```bash
cargo run --package spikard-examples --bin grpc
```

The server listens on `http://127.0.0.1:8000` and speaks HTTP/2 without TLS. It has no server reflection, so a client
needs the `.proto` file. Save this as `userservice.proto`:

```text
syntax = "proto3";

package userservice;

service UserService {
  rpc GetUser(GetUserRequest) returns (User);
}

message GetUserRequest {
  int32 id = 1;
}

message User {
  int32 id = 1;
  string name = 2;
  string email = 3;
  string created_at = 4;
}
```

In another terminal, with [grpcurl](https://github.com/fullstorydev/grpcurl):

```bash
grpcurl -plaintext -proto userservice.proto -d '{"id":1}' 127.0.0.1:8000 userservice.UserService/GetUser
```

```json
{
  "id": 1,
  "name": "Ada",
  "email": "ada@example.com",
  "createdAt": "2026-01-01T00:00:00Z"
}
```

Run only the tests of this example:

```bash
cargo test --package spikard-examples grpc::
```

The summary line reports `2 passed`.
