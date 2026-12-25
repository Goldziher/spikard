# frozen_string_literal: true

require "open3"
require "rbconfig"

# Checks the files of the gem, without the native extension.
RSpec.describe Gem::Specification do
  let(:root) { File.expand_path("../..", __dir__) }
  let(:files) { Dir.chdir(root) { described_class.load("spikard.gemspec").files } }

  it "ships only RBS files from sig" do
    signatures = files.grep(%r{\Asig/})

    expect(signatures).to(include("sig/app.rbs", "sig/types.rbs"))
    expect(signatures.reject { |file| File.extname(file) == ".rbs" }).to(be_empty)
  end

  it "ships Ruby files that parse" do
    sources = files.grep(%r{\Alib/.*\.rb\z})

    expect(sources).to(include("lib/spikard/app.rb", "lib/spikard/service.rb"))
    sources.each do |source|
      output, status = Open3.capture2e(RbConfig.ruby, "-c", File.join(root, source))
      expect(status).to(be_success, output)
    end
  end

  it "does not depend on dry-struct at run time" do
    names = Dir.chdir(root) { described_class.load("spikard.gemspec").runtime_dependencies.map(&:name) }

    expect(names).not_to(include("dry-struct"))
  end
end
