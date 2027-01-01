---
status: accepted
date: 2026-12-31
decision-makers: ["Project maintainers"]
amends: ["0003", "0008", "0009", "0010", "0012", "0013", "0024"]
---

# Restate the code references of the pre-1.0 decisions

## Context and Problem Statement

ADR 0003, 0008, 0009, 0010, 0012, 0013 and 0024 cite files, types and signatures that the tree does not have. A reader
or an agent that follows them looks for code that moved, changed or was never written. An accepted record is not
edited. How does the log point at the 1.0 code without changing what was decided?

## Considered Options

- One amending record that restates the affected sections
- One amending record for each affected ADR
- Supersede each affected ADR with a rewritten record

## Decision Outcome

Chosen option: "One amending record that restates the affected sections", because the decisions themselves stand and
only their references to the code are wrong. Where this record and an amended one name a different file, type, signature
or test, this record is right.

### ADR 0003: validation and fixtures

- The validation engine is `crates/spikard-core/src/validation/`, which uses the `jsonschema` crate. The HTTP checks of
  the content type and the content length are in `crates/spikard-http/src/middleware/validation.rs`.
- The e2e suites are generated from `fixtures/` (`[crates.e2e]` in `alef.toml`). `testing_data/` holds the schemas and
  the inputs of other tests.
- Validation failures are RFC 9457 problem documents (ADR 0029), built from `ProblemDetails` in
  `crates/spikard-core/src/problem.rs`.

### ADR 0008: dependency injection

The trait is in `crates/spikard-core/src/di/dependency.rs`. It takes the request data, not an HTTP request:

```rust
fn resolve(
    &self,
    request: &RequestData,
    resolved: &ResolvedDependencies,
) -> BoxFuture<'_, Result<Arc<dyn Any + Send + Sync>, DependencyError>>;
```

`ServerConfigBuilder` in `crates/spikard-http/src/config/builder.rs` registers dependencies with `provide_value`,
`provide_factory` and `provide`. The factory of `provide_factory` receives only the resolved dependencies:

```rust
pub fn provide_factory<F, Fut, T>(mut self, key: impl Into<String>, factory: F) -> Self
where
    F: Fn(&spikard_core::di::ResolvedDependencies) -> Fut + Send + Sync + Clone + 'static,
    Fut: std::future::Future<Output = Result<T, String>> + Send + 'static,
    T: Send + Sync + 'static,
```

A factory that needs the request is built with `FactoryDependency::builder` and registered with `provide`.
`DependencyInjectingHandler` in `crates/spikard-http/src/di_handler.rs` wraps an `Arc<dyn Handler>`, whose `call` takes
a `RequestData`. It runs the cleanup tasks also when the handler panics or the request is cancelled.

The Python, TypeScript, Ruby, PHP and WebAssembly APIs that ADR 0008 shows were not built. The language bindings have
no dependency injection API.

### ADR 0009: panic shielding

The decision stands: a panic does not cross into a host language, and a panic in a request becomes an error response.
`shield_panic`, `StructuredError` and `HandlerResult::error` do not exist, and `Handler` is not implemented for
`Arc<H>`.

- The server catches panics in `crates/spikard-http/src/server/layers/shield.rs`, the first step of the request pipeline
  (ADR 0028), and again inside the hooks step so that the `on_error` hooks run.
- The response is the problem document of `Error::Panic` in `crates/spikard-http/src/error.rs`: status 500 and code
  `internal_server_error`, without the text of the panic unless `ServerConfig::expose_error_details` is on. It replaces
  the `{ error, code, details }` body and the code `panic`.
- The guards of the bindings are in generated or binding code, for example `crates/spikard-ffi/src/lib.rs`,
  `crates/spikard-jni/src/lib.rs`, `crates/spikard-node/src/lib.rs`, `crates/spikard-php/src/lib.rs` and
  `packages/ruby/ext/spikard_rb/src/lib.rs`. PyO3 and Rustler catch panics at their own boundaries.
- `scripts/check_binding_panics.py` fails when the Rust of a generated binding can panic.
- The fixture directory for panics that ADR 0009 names was not created.

### ADR 0010: Protobuf code generation

The generator is in `crates/spikard-cli/src/codegen/protobuf/`:

- `compiler.rs` reads proto3 files with `protox` and `prost-reflect` into the types of `schema.rs`.
- `generators/` has one generator for each language, including Elixir. The type mapping is in `generators/base.rs`.

The tests are `crates/spikard-cli/tests/protobuf_snapshots.rs`, `crates/spikard-cli/tests/protobuf_rust_compiles.rs`
and `crates/spikard-cli/tests/generated_code_quality.rs`. The last one runs the toolchain of a language over generated
code; for Protobuf it covers TypeScript only. The other quality gates that ADR 0010 requires for Protobuf output are a
goal, not a check.

The server trait is `GrpcHandler` in `crates/spikard-http/src/grpc/handler.rs`, behind the `unstable-grpc` feature. Its
method is:

```rust
fn call(&self, request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>>;
```

The Python handler class that ADR 0010 shows does not exist, because no binding exposes gRPC handlers (ADR 0037).

### ADR 0012: gRPC tests

- The server test is `crates/spikard-http/tests/grpc_server_integration.rs`.
- The code generation tests are the three files listed for ADR 0010.
- The per-binding gRPC test files and their test counts that ADR 0012 lists do not exist. The generated gRPC suites,
  for example `e2e/python/tests/test_grpc.py`, are part of the e2e matrix and do not show that a binding serves gRPC.
- The workflows are `.github/workflows/ci-rust.yaml`, `.github/workflows/ci-bindings.yaml`,
  `.github/workflows/ci-codegen.yaml` and `.github/workflows/ci-validate.yaml`. There is no workflow for each language.

### ADR 0013: GraphQL over HTTP

`GraphQLHandler` in `crates/spikard-graphql/src/handler.rs` implements `Handler`. There is no `Route::new` and no
`Router` type. A route is built from its metadata and passed to the server with its handler:

```rust
let route = Route::from_metadata(route_metadata.clone(), &SchemaRegistry::new())?;
let app = Server::with_handlers_and_metadata(
    config.clone(),
    vec![(route, handler as Arc<dyn Handler>)],
    vec![route_metadata],
)?;
Server::run_with_config(app, config).await?;
```

The full example, and the status codes of the errors, are in the module documentation of
`crates/spikard-graphql/src/routes.rs`.

### ADR 0024: WASM e2e is contract testing

The WASM suite is still contract testing against the mock server, and `App` and `RouteBuilder` are still excluded from
the WASM package. The WASM harness generator and its `use_server_pattern` gate were removed with their file, so nothing
in `crates/spikard-e2e-http` has to keep them. The label is in `[crates.test.wasm]` in `alef.toml` and in
`crates/spikard-e2e-http/binding-gaps.json`. The unit suite that ADR 0024 described as later work exists:
`crates/spikard-wasm/tests/package.test.ts` loads the built package.

### Consequences

- Good, because every `crates/` path that this record cites exists.
- Bad, because a reader of an amended record has to read this one too, and the old paths stay in the old text.

### Confirmation

`adrlint lint` and `adrlint lock --check` pass. Each path of this record was checked against the tree when it was
written; no test keeps them current.

## Pros and Cons of the Options

### One amending record that restates the affected sections

- Good, because the corrections are in one place.
- Bad, because the record covers several subjects.

### One amending record for each affected ADR

- Good, because each record has one subject.
- Bad, because seven short records add more to the log than they explain.

### Supersede each affected ADR with a rewritten record

- Good, because a reader gets one current text for each subject.
- Bad, because it reopens decisions that did not change.
