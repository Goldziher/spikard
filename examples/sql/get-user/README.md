# Get a user

One annotated query. `spikard generate sql` writes its route, an OpenAPI document and the data for a handler stub.

Run it from the repository root:

```bash
cargo run --package spikard-cli -- generate sql examples/sql/get-user/get_user.sql \
  --schema examples/sql/get-user/schema.sql --output target/get-user --lang python
```

`target/get-user/` then has `handlers.json`, `openapi.json` and `spikard-sql.json`. The test
`crates/spikard-cli/tests/sql_example.rs` runs the same command and checks the route.
