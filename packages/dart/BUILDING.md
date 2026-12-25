# Building spikard Dart bindings

## Prerequisites

Install the flutter_rust_bridge codegen tool (one-time setup):

```sh
cargo install flutter_rust_bridge_codegen
```

## Build steps

Run the commands of steps 1 and 3 in `packages/dart`.

1. Build the Rust binding crate:

   ```sh
   cargo build --release --manifest-path rust/Cargo.toml
   ```

2. Run the FRB codegen to generate Dart bridge files:

   ```sh
   flutter_rust_bridge_codegen generate
   ```

   Alternatively, use alef which runs this step automatically via the configured
   post-build hook:

   ```sh
   alef build --lang=dart
   ```

3. Fetch Dart dependencies and run the test suite:

   ```sh
   dart pub get
   export FRB_DART_LOAD_EXTERNAL_LIBRARY_NATIVE_LIB_DIR="$PWD/rust/target/release"
   dart analyze
   dart test
   dart run example/spikard_example.dart
   ```
