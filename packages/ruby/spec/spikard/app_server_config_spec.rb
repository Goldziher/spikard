# frozen_string_literal: true

require "json"
require "net/http"
require "rbconfig"
require "socket"
require "timeout"

require_relative "../../lib/spikard"

RSpec.describe Spikard::App do
  let(:lib_dir) { File.expand_path("../../lib", __dir__) }

  let(:port) do
    server = TCPServer.new("127.0.0.1", 0)
    server.addr[1].tap { server.close }
  end

  # `App#run` blocks until the server stops, so the server runs in its own process.
  def ping(config_source)
    script = <<~RUBY
      require "spikard"
      app = Spikard::App.new.config(#{config_source})
      app.get("/ping") { { ok: true } }
      app.run
    RUBY
    pid = Process.spawn(RbConfig.ruby, "-I", lib_dir, "-e", script)
    first_response
  ensure
    if pid
      Process.kill("KILL", pid)
      Process.wait(pid)
    end
  end

  def first_response
    Timeout.timeout(20) do
      Net::HTTP.get_response(URI("http://127.0.0.1:#{port}/ping"))
    rescue Errno::ECONNREFUSED
      sleep(0.1)
      retry
    end
  end

  {
    "a Hash" => lambda(&:inspect),
    "a JSON string" => -> (fields) { JSON.generate(fields).dump },
    "a ServerConfig" => -> (fields) { "Spikard::ServerConfig.new(**#{fields.inspect})" }
  }.each do |form, source|
    it "applies the server configuration given as #{form}" do
      response = ping(source.call({port: port, enable_request_id: true}))

      expect(response.code).to(eq("200"))
      expect(JSON.parse(response.body)).to(eq({"ok" => true}))
      expect(response["x-request-id"]).to(match(/\A\h{8}(-\h{4}){3}-\h{12}\z/))
    end
  end

  it "keeps the default of a field that is not set" do
    response = ping({port: port}.inspect)

    expect(response.code).to(eq("200"))
    expect(response["x-request-id"]).to(be_nil)
  end

  it "keeps every default when no configuration is given" do
    expect { described_class.new.into_router }.not_to(raise_error)
  end

  it "treats a nil configuration as absent" do
    expect { described_class.new(config: nil).into_router }.not_to(raise_error)
  end

  it "accepts a native call without the configuration argument" do
    expect { Spikard.const_get(:Native).app_into_router([]) }.not_to(raise_error)
  end

  it "names the invalid field" do
    app = described_class.new(config: {enable_request_id: true, port: "eighty"})

    expect { app.into_router }.to(raise_error(ArgumentError, /server configuration: `port`: invalid type: string/))
  end

  it "rejects an unknown key before the server listens" do
    app = described_class.new(config: {compression: {gzipp: true}})

    expect { app.run }.to(raise_error(ArgumentError, /`compression`: unknown field `gzipp`/))
  end

  it "rejects a configuration that is not an object" do
    app = described_class.new(config: "[]")

    expect { app.into_router }.to(raise_error(ArgumentError, /invalid server configuration/))
  end
end
