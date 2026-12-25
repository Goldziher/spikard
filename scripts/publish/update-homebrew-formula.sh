#!/usr/bin/env bash
set -euo pipefail

#   TAG=v0.16.0 VERSION=0.16.0 \

tag="${TAG:?TAG is required (e.g. v0.16.0)}"
version="${VERSION:?VERSION is required (e.g. 0.16.0)}"
tap_dir="${TAP_DIR:?TAP_DIR is required (path to homebrew-tap checkout)}"

formula="${tap_dir}/Formula/spikard.rb"

[[ -f "$formula" ]] || {
  echo "Missing $formula" >&2
  exit 1
}

revision="${REVISION:-$(git rev-parse "${tag}^{commit}")}"
[[ -n "$revision" ]] || {
  echo "Could not resolve git revision for $tag" >&2
  exit 1
}

# The bottle is published for macOS 15 and later, the default bottle-floor of homebrew-build-bottles. That action
# refuses a binary that needs a newer macOS, which the one of a macOS 26 runner does without the deployment target. ~keep
write_formula() {
  cat >"$formula" <<EOF
# typed: false
# frozen_string_literal: true

class Spikard < Formula
  desc "Rust-centric multi-language HTTP framework with polyglot bindings"
  homepage "https://github.com/Goldziher/spikard"
  version "${version}"
  url "https://github.com/Goldziher/spikard.git",
      tag:      "${tag}",
      revision: "${revision}"
  license "MIT"

  depends_on "pkg-config" => :build
  depends_on "rust" => :build

  def install
    ENV["MACOSX_DEPLOYMENT_TARGET"] = "15.0" if OS.mac?
    system "cargo", "install", *std_cargo_args(path: "crates/spikard-cli")
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/spikard --version")
  end
end
EOF
}

write_formula

echo "Updated formula: $formula"
