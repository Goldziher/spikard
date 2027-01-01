#!/bin/sh
# Check an installed CLI: it generates one project for every cell of the guaranteed matrix of ADR 0032, which is
# OpenAPI, AsyncAPI and OpenRPC for Rust, Python, TypeScript and Ruby.
#
# usage: check_generation.sh SCHEMAS_DIRECTORY COMMAND [ARGUMENT ...]
#
# It runs in an image without a language toolchain, so it needs only a POSIX shell and mktemp.
set -eu

if [ "$#" -lt 2 ]; then
  echo 'usage: check_generation.sh SCHEMAS_DIRECTORY COMMAND [ARGUMENT ...]' >&2
  exit 2
fi
schemas=$(cd "$1" && pwd)
shift

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"

for cell in openapi:todo-api.openapi.yaml asyncapi:chat-service.asyncapi.yaml jsonrpc:user-api.openrpc.json; do
  protocol=${cell%%:*}
  schema=${cell#*:}
  cp "$schemas/$schema" "$schema"
  for target in rust:rs python:py typescript:ts ruby:rb; do
    language=${target%:*}
    extension=${target#*:}
    out=$protocol-$language
    if ! "$@" generate "$protocol" "$schema" --lang "$language" --out "$out"; then
      echo "$protocol for $language: generation failed" >&2
      exit 1
    fi
    for file in "models.$extension" "handlers.$extension"; do
      if [ ! -s "$out/$file" ]; then
        echo "$protocol for $language: $file is missing or empty" >&2
        exit 1
      fi
    done
  done
done
echo "generated every cell of the guaranteed matrix: $*"
