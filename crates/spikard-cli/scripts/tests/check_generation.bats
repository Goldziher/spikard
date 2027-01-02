#!/usr/bin/env bats

setup() {
  SCRIPT="$BATS_TEST_DIRNAME/../check_generation.sh"
  SCHEMAS="$BATS_TEST_DIRNAME/../../../../testing_data/schemas"
  STUB="$BATS_TEST_TMPDIR/spikard"
}

# A stand-in for the CLI that records each call and writes the two files, except for the language in `$1`.
stub_cli() {
  cat >"$STUB" <<STUB
#!/bin/sh
echo "\$2 \$5" >>"$BATS_TEST_TMPDIR/calls"
[ "\$5" = "$1" ] && exit 0
mkdir -p "\$7"
for extension in rs py ts rb; do
  echo code >"\$7/models.\$extension"
  echo code >"\$7/handlers.\$extension"
done
STUB
  chmod +x "$STUB"
}

@test "every cell of the guaranteed matrix is generated" {
  stub_cli none
  run sh "$SCRIPT" "$SCHEMAS" "$STUB"
  [ "$status" -eq 0 ]
  [ "$(sort -u "$BATS_TEST_TMPDIR/calls" | wc -l)" -eq 12 ]
}

@test "a run that writes nothing fails" {
  stub_cli ruby
  run sh "$SCRIPT" "$SCHEMAS" "$STUB"
  [ "$status" -eq 1 ]
  [[ "$output" == *"openapi for ruby: models.rb is missing or empty"* ]]
}

@test "a failing command fails" {
  run sh "$SCRIPT" "$SCHEMAS" false
  [ "$status" -eq 1 ]
  [[ "$output" == *"openapi for rust: generation failed"* ]]
}

@test "a missing command is a usage error" {
  run sh "$SCRIPT" "$SCHEMAS"
  [ "$status" -eq 2 ]
}
