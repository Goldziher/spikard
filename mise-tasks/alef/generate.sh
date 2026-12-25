#!/usr/bin/env bash
#MISE description="Regenerate all Alef-managed outputs and build the Dart bridge crate"
set -euo pipefail

cargo run -p spikard-alef --release -- all --clean
# ~keep `alef all` does not apply the text_replacements of alef.toml; this task does, and formats the result.
mise run alef:replace
# ~keep Invoke cargo build for spikard-dart to trigger FRB codegen and the
# fix_handler_executor_calls() rewrite. alef's generate phase only regenerates Rust source
# files; FRB codegen and the rewrite only run during cargo build, so a failed build fails the task.
if command -v cargo >/dev/null 2>&1; then
  cargo build --quiet --manifest-path packages/dart/rust/Cargo.toml
else
  echo "cargo not available; skipping spikard-dart build"
fi
