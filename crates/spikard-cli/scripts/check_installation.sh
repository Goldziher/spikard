#!/bin/sh
# Check an installed CLI: it reports the version, and its MCP server lists the tools over stdio.
#
# usage: check_installation.sh VERSION COMMAND [ARGUMENT ...]
#
# It runs in minimal images, so it needs only a POSIX shell, grep and mktemp.
set -eu

if [ "$#" -lt 2 ]; then
  echo 'usage: check_installation.sh VERSION COMMAND [ARGUMENT ...]' >&2
  exit 2
fi
version=$1
shift

wait_seconds=${SPIKARD_CHECK_SECONDS:-60}
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir "$work/project"

# The working directory has nothing to do with the installation, like that of an MCP client.
cd "$work/project"

reported=$("$@" --version)
if [ "$reported" != "spikard $version" ]; then
  echo "expected 'spikard $version', got '$reported'" >&2
  exit 1
fi

requests() {
  # Each request names its MCP revision; there is no handshake.
  meta='{"io.modelcontextprotocol/protocolVersion":"2026-07-28","io.modelcontextprotocol/clientCapabilities":{}}'
  printf '{"jsonrpc":"2.0","id":%s,"method":"%s","params":{"_meta":%s}}\n' \
    1 server/discover "$meta" \
    2 tools/list "$meta"
  # The server ends with its input, so the input stays open until the answer is there.
  waited=0
  while [ "$waited" -lt "$wait_seconds" ] && ! grep -q '"id":2' "$work/answers" 2>/dev/null; do
    sleep 1
    waited=$((waited + 1))
  done
}

: >"$work/answers"
requests | "$@" mcp --root "$work/project" >"$work/answers"

tools=$(grep -o '"inputSchema"' "$work/answers" | grep -c . || true)
if [ "$tools" -eq 0 ] || ! grep -q '"generate_openapi"' "$work/answers"; then
  echo 'the MCP server did not list its tools:' >&2
  cat "$work/answers" >&2
  exit 1
fi
echo "spikard $version lists $tools MCP tools: $*"
