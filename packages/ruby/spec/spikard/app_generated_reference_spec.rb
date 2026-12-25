# frozen_string_literal: true

require "fileutils"
require "json"
require "open3"
require "rbconfig"
require "tmpdir"

require_relative "../../lib/spikard"

# The project that `spikard generate openapi` writes is the snapshot for
# testing_data/openapi_schemas/user_crud.yaml. Its tests call the generated server through the
# generated client.
RSpec.describe Spikard::App do
  let(:directory) { Dir.mktmpdir }

  before do
    Dir.glob(File.join(tests, "fixtures/matrix/openapi_3_0/ruby/user_crud.yaml/*.txt")).each do |file|
      FileUtils.cp(file, File.join(directory, File.basename(file, ".txt")))
    end
  end

  after { FileUtils.remove_entry(directory) }

  def tests
    File.expand_path("../../../../crates/spikard-codegen/tests", __dir__)
  end

  # The generated models need the gem dry-struct. The bundle of this package does not have it, so the
  # project runs with the gems that are installed.
  def environment
    outer = defined?(Bundler) ? Bundler.unbundled_env : ENV.to_h
    outer.merge("RUBYLIB" => File.expand_path("../../lib", __dir__))
  end

  # How many of the generated tests ran, how many failed and how many problems were outside of them.
  def results
    command = [RbConfig.ruby, "-S", "rspec", "--format", "json", "--out", "report.json", "operations_spec.rb"]
    output, = Open3.capture2e(environment, *command, chdir: directory, unsetenv_others: true)
    report = File.join(directory, "report.json")
    raise output unless File.exist?(report)

    summary = JSON.parse(File.read(report)).fetch("summary")
    FileUtils.rm(report)
    summary.values_at("example_count", "failure_count", "errors_outside_of_examples_count")
  end

  # Each operation of the document has one test.
  it "passes the generated tests once the handlers are written" do
    stubs = results
    FileUtils.cp(File.join(tests, "reference/handlers.rb"), directory)

    expect([stubs, results]).to(eq([[9, 9, 0], [9, 0, 0]]))
  end
end
