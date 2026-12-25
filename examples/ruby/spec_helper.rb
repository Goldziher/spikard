# frozen_string_literal: true

require "json"
require "net/http"
require "rbconfig"
require "socket"
require "timeout"

# Runs an example on a free port and calls it over HTTP.
class ExampleServer
  HOST = "127.0.0.1"
  STARTUP_SECONDS = 30
  POLL_SECONDS = 0.05
  STOP_SECONDS = 10

  def initialize(app, env)
    probe = TCPServer.new(HOST, 0)
    @port = probe.addr[1]
    probe.close
    @pid = Process.spawn({**env, "SPIKARD_SERVER_PORT" => @port.to_s}, RbConfig.ruby, app)
  end

  # Wait until the server accepts a connection.
  def wait_until_ready
    Timeout.timeout(STARTUP_SECONDS, nil, "the example did not start in time") do
      until accepts_connection?
        raise "the example exited before it was ready" if exited?

        sleep(POLL_SECONDS)
      end
    end
  end

  # Send one request and return the response.
  def request(method, path, body: nil, headers: {})
    headers = {"content-type" => "application/json", **headers} if body
    Net::HTTP.start(HOST, @port) { |http| http.send_request(method, path, body, headers) }
  end

  def stop
    return if exited?

    Process.kill("TERM", @pid)
    Timeout.timeout(STOP_SECONDS) { Process.wait(@pid) }
  rescue Timeout::Error
    Process.kill("KILL", @pid)
    Process.wait(@pid)
  end

  private

  def accepts_connection?
    TCPSocket.new(HOST, @port).close
    true
  rescue Errno::ECONNREFUSED
    false
  end

  def exited?
    @exited ||= !Process.wait(@pid, Process::WNOHANG).nil?
  end
end

# Starts the `app.rb` of the example that a spec belongs to.
module ExampleHelpers
  def app_path
    File.expand_path("../app.rb", File.dirname(self.class.metadata[:absolute_file_path]))
  end

  # Start the example, with extra environment variables. It stops when the test ends.
  def start(env = {})
    server = ExampleServer.new(app_path, env)
    servers << server
    server.wait_until_ready
    server
  end

  def servers
    @servers ||= []
  end
end

RSpec.configure do |config|
  config.disable_monkey_patching!
  config.include(ExampleHelpers)
  config.after { servers.each(&:stop) }
end
