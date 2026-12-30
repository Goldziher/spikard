#!/usr/bin/env bats

setup() {
  SCRIPT="$BATS_TEST_DIRNAME/../check_installation.sh"
  STUB="$BATS_TEST_TMPDIR/spikard"
  export SPIKARD_CHECK_SECONDS=2
}

# A stand-in for the CLI that reports a version and answers the third line of its input.
stub_cli() {
  cat >"$STUB" <<STUB
#!/bin/sh
if [ "\$1" = --version ]; then echo "spikard $1"; exit; fi
echo "\$PWD \$*" >"$BATS_TEST_TMPDIR/call"
read -r _; read -r _; read -r _
echo '$2'
cat >/dev/null
STUB
  chmod +x "$STUB"
}

@test "an installation that lists its tools passes" {
  stub_cli 1.2.3 '{"id":2,"result":{"tools":[{"name":"generate_openapi","inputSchema":{}},{"name":"b","inputSchema":{}}]}}'
  run sh "$SCRIPT" 1.2.3 "$STUB"
  [ "$status" -eq 0 ]
  [ "$output" = "spikard 1.2.3 lists 2 MCP tools: $STUB" ]
}

@test "the server runs outside the directory of the caller" {
  stub_cli 1.2.3 '{"id":2,"result":{"tools":[{"name":"generate_openapi","inputSchema":{}}]}}'
  cd "$BATS_TEST_TMPDIR"
  run sh "$SCRIPT" 1.2.3 "$STUB"
  [ "$status" -eq 0 ]
  run cat "$BATS_TEST_TMPDIR/call"
  [[ "$output" != "$BATS_TEST_TMPDIR "* ]]
  [[ "$output" == *"/project mcp --root "* ]]
}

@test "another version fails" {
  stub_cli 1.2.2 ''
  run sh "$SCRIPT" 1.2.3 "$STUB"
  [ "$status" -eq 1 ]
  [[ "$output" == *"expected 'spikard 1.2.3', got 'spikard 1.2.2'"* ]]
}

@test "a server without tools fails" {
  stub_cli 1.2.3 '{"id":2,"result":{"tools":[]}}'
  run sh "$SCRIPT" 1.2.3 "$STUB"
  [ "$status" -eq 1 ]
  [[ "$output" == *"did not list its tools"* ]]
}

@test "a missing command is a usage error" {
  run sh "$SCRIPT" 1.2.3
  [ "$status" -eq 2 ]
}
