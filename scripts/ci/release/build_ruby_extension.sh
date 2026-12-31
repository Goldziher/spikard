#!/bin/sh
# Compiles the Ruby extension for the platform and the Ruby this runs on, into OUTPUT_DIR/<Ruby ABI>/, where
# build_platform_gem.rb reads it.
#
# usage: build_ruby_extension.sh OUTPUT_DIR
#
# In a `ruby:*-alpine` or `ruby:*-bookworm` container it first installs a compiler and Rust. The container decides the C
# library the gem needs: musl, or a glibc no newer than the one in the image. POSIX sh, because Alpine has no bash.
set -eu

output=$1
root=$(cd "$(dirname "$0")/../../.." && pwd)
extension_dir="$root/packages/ruby/ext/spikard_rb/native"

if command -v apk >/dev/null; then
  apk add --no-cache build-base clang-dev curl
  # ~keep bindgen loads libclang at run time, which a statically linked build script cannot do on musl.
  export RUSTFLAGS="-C target-feature=-crt-static"
elif [ "$(id -u)" = 0 ] && command -v apt-get >/dev/null; then
  apt-get update
  apt-get install --yes --no-install-recommends clang libclang-dev
fi
if ! command -v cargo >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs -o /tmp/rustup-init.sh
  sh /tmp/rustup-init.sh -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN"
  . "$HOME/.cargo/env"
  export RUSTUP_TOOLCHAIN="$RUST_TOOLCHAIN"
fi

gem install rb_sys --version "~> 0.9.130" --no-document
(cd "$extension_dir" && rm -f Makefile spikard_rb.so spikard_rb.bundle && ruby extconf.rb && make)
library=$(ruby -rrbconfig -e 'print "spikard_rb.#{RbConfig::CONFIG["DLEXT"]}"')
abi=$(ruby -rrbconfig -e 'print RbConfig::CONFIG.fetch("ruby_version")')
mkdir -p "$output/$abi"
cp "$extension_dir/$library" "$output/$abi/"
