#!/usr/bin/env bash
#MISE description="Synchronize version across all package manifests and regenerate everything"
#MISE alias="versions:sync"
set -euo pipefail

alef=(cargo run -p spikard-alef --release --)
"${alef[@]}" sync-versions
# ~keep Before `all`, which reads the README templates.
python3 scripts/ci/release/version_pins.py --write
python3 scripts/ci/python/docs_build.py render
# ~keep `alef all --clean` regenerates every Alef-managed output (readme, docs, bindings,
# scaffold, stubs, e2e, test-apps) in the correct internal order. Do NOT re-expand this into
# individual sub-commands: hand-ordering `docs` before `generate --clean` lets the clean wipe
# docs/reference/ after it is written. `all` runs them in dependency order.
"${alef[@]}" all --clean
# ~keep `all` renders the e2e tests again without the text_replacements of alef.toml; this task applies them and formats
# ~keep the result.
mise run alef:replace
# ~keep spikard-ffi's build.rs writes the C header, and its copy for Go, only when this variable is
# set. `alef all` sets it only when an exported name or type changed, not for documentation or
# parameters, so write the header here in every case.
ALEF_EXPORT_GENERATED_HEADERS=1 cargo build -p spikard-ffi
# ~keep dart FRB codegen + fix_handler_executor_calls() only run during cargo build, not during
# `alef all` (which emits Rust source only).
cargo build --manifest-path packages/dart/rust/Cargo.toml
# ~keep `alef sync-versions` only warns when a lockfile cannot be updated, so every lockfile is updated here again and
# ~keep a failure ends the task. test_apps/ is left out: it needs this version from crates.io, which does not have it
# ~keep before the release. test-published-packages.yaml updates that lockfile.
locks=$(git ls-files -- '*Cargo.lock' ':!test_apps')
if [[ -z "$locks" ]]; then
  echo "found no Cargo.lock to update" >&2
  exit 1
fi
count=0
for lock in $locks; do
  cargo update --manifest-path "${lock%.lock}.toml" --workspace
  count=$((count + 1))
done
echo "updated $count lockfiles"
