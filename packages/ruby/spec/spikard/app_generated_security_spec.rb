# frozen_string_literal: true

require "fileutils"
require "json"
require "net/http"
require "openssl"
require "rbconfig"
require "socket"
require "timeout"
require "tmpdir"

require_relative "../../lib/spikard"

# The project that `spikard generate openapi` writes is the snapshot for
# testing_data/openapi_schemas/security_3_1.yaml.
RSpec.describe Spikard::App do
  let(:command) do
    [RbConfig.ruby, "-I", File.expand_path("../../lib", __dir__), "-I", ".", "server.rb", port.to_s]
  end

  let(:directory) { Dir.mktmpdir }

  let(:port) do
    server = TCPServer.new("127.0.0.1", 0)
    server.addr[1].tap { server.close }
  end

  # The models need dry-struct, which the package does not depend on. These routes do not read them.
  let(:dry) do
    <<~RUBY
      module Dry
        class Struct
          def self.attribute(*) = nil
          def self.schema = []
          def self.new(attributes) = attributes
        end

        def self.Types = Module.new { const_set(:Bool, nil) }
      end
    RUBY
  end

  let(:server) do
    <<~RUBY
      require "./handlers"

      module Answers
        Routes::OPERATIONS.each { |name| define_singleton_method(name) { |*, **| { ok: true } } }

        module_function

        def authorize_oauth(_request, _scopes) = 401
        def authorize_oidc(_request, _scopes) = 403
        def authorize_partner_key(_request, _scopes) = 200
        def authorize_client_certificate(_request, _scopes) = 500
        def authorize_basic_auth(_request, _scopes) = 200
      end

      Routes.create_app(Answers, SECURITY).config({port: Integer(ARGV.fetch(0))}).run
    RUBY
  end

  before do
    %w[models routes handlers].each do |name|
      FileUtils.cp(File.join(projects, "ruby.#{name}.rb.txt"), File.join(directory, "#{name}.rb"))
    end

    {"dry-struct.rb" => dry, "dry-types.rb" => "", "server.rb" => server}.each do |name, code|
      File.write(File.join(directory, name), code)
    end
  end

  after { FileUtils.remove_entry(directory) }

  def projects
    File.expand_path("../../../../crates/spikard-codegen/tests/fixtures/security_projects", __dir__)
  end

  def secret
    "a-test-secret-of-at-least-32-bytes"
  end

  def with_server
    env = {
      "BEARER_AUTH_JWT_SECRET" => secret,
      "API_KEY_KEYS" => "report-key,second-key"
    }
    pid = Process.spawn(env, *command, chdir: directory)
    wait_for_server
    yield
  ensure
    if pid
      Process.kill("KILL", pid)
      Process.wait(pid)
    end
  end

  def wait_for_server
    Timeout.timeout(20) do
      status("/health", {})
    rescue Errno::ECONNREFUSED
      sleep(0.1)
      retry
    end
  end

  def status(path, headers, body = nil)
    request = (body ? Net::HTTP::Put : Net::HTTP::Get).new(path, headers)
    if body
      request["Content-Type"] = "application/json"
      request.body = JSON.generate(body)
    end

    Net::HTTP.start("127.0.0.1", port) { |http| http.request(request) }.code.to_i
  end

  def token(*roles)
    claims = {sub: "tester", exp: Time.now.to_i + 600, roles: roles}
    signed = [{alg: "HS256", typ: "JWT"}, claims].map { |part| encode(JSON.generate(part)) }.join(".")
    {"Authorization" => "Bearer #{signed}.#{encode(OpenSSL::HMAC.digest("SHA256", secret, signed))}"}
  end

  def encode(part)
    [part].pack("m0").tr("+/", "-_").delete("=")
  end

  def key(value = "report-key")
    {"X-Reports-Key" => value}
  end

  def requests
    [
      ["/health", {}, 200],
      ["/feed", {}, 200],
      ["/me", {}, 401],
      ["/me", key, 401],
      ["/me", token, 200],
      ["/admin", token, 403],
      ["/admin", token("admin"), 200],
      ["/reports", {}, 401],
      ["/reports", key("another"), 401],
      ["/reports", key, 200],
      ["/either", {}, 401],
      ["/either", key, 200],
      ["/oidc", {}, 403],
      ["/mtls", {}, 401],
      ["/basic", {}, 200]
    ]
  end

  it "refuses a request without the credentials of its operation" do
    expected = requests
    answers = with_server { expected.map { |path, headers, _| [path, headers, status(path, headers)] } }

    expect(answers).to(eq(expected))
  end

  it "needs two schemes together and answers with the documented status" do
    answers = with_server do
      [token, key, token.merge(key)].map { |headers| status("/reports/7", headers, {ok: true}) }
    end

    expect(answers).to(eq([401, 401, 201]))
  end

  it "does not start without a secret" do
    env = {"BEARER_AUTH_JWT_SECRET" => nil}
    output = IO.popen([env, *command, {chdir: directory, err: %i[child out]}], &:read)

    expect(output).to(include("set the environment variable BEARER_AUTH_JWT_SECRET"))
  end
end
