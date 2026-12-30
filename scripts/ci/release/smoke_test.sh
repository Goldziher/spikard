#!/bin/sh
# Installs one built binding package and calls into its native library.
#
# usage: smoke_test.sh python|ruby|node ARTIFACT_DIR
#
# Only the built artifact is installed, so a package without a library for this platform fails here instead of falling
# back to a source build. Needs only the language runtime. POSIX sh, because Alpine has no bash.
set -eu

binding=$1
artifacts=$(cd "$2" && pwd)
root=$(cd "$(dirname "$0")/../../.." && pwd)
# ~keep Outside the checkout, so that nothing is imported from the sources.
work=$(mktemp -d)
cd "$work"

case "$binding" in
python)
  python -m pip install --only-binary :all: "$artifacts"/*.whl
  python -c 'import spikard; assert spikard.ContactInfo(name="smoke").name == "smoke"'
  ;;
ruby)
  # ~keep A platform gem must install on a machine without Rust, so a runner that has cargo hides it.
  while command -v cargo >/dev/null 2>&1; do
    cargo_dir=$(dirname "$(command -v cargo)")
    stripped=$(printf '%s' "$PATH" | tr ':' '\n' | grep -vxF -e "$cargo_dir" -e "$cargo_dir/" | paste -sd: -)
    [ "$stripped" != "$PATH" ] || {
      echo "cannot take cargo off PATH: $cargo_dir" >&2; exit 1
    }
    PATH=$stripped
  done
  echo "no cargo on PATH; $(ruby -v)"
  gem install "$artifacts"/*.gem --no-document
  ruby -e 'require "spikard"; raise "wrong value" unless Spikard::ContactInfo.new(name: "smoke").name == "smoke"'
  ;;
node)
  mkdir main npm
  cp "$root"/crates/spikard-node/*.cjs "$root"/crates/spikard-node/*.mjs "$root/crates/spikard-node/package.json" main/
  cp "$artifacts"/index.js main/
  tar -xzf "$artifacts"/node-bindings-*.tar.gz -C .
  # ~keep `napi create-npm-dirs` makes a directory for every target; only the built one holds a library.
  native=$(find npm -name '*.node')
  npm pack ./main "./$(dirname "$native")"
  # ~keep The other platform packages of this version are not published yet. They are optional, so npm skips them.
  npm init --yes >/dev/null
  npm install --no-audit --no-fund ./*.tgz
  node -e 'const { App } = require("@spikard/node/service"); new App(); require("@spikard/node")'
  ;;
*)
  echo "unknown binding: $binding" >&2
  exit 2
  ;;
esac
echo "$binding: the package from $artifacts loads and runs"
