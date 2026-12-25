#!/usr/bin/env ruby
# frozen_string_literal: true

# Drives the ergonomic smoke server with real HTTP requests and asserts:
#
# - a valid body  -> 2xx with the typed DTO serialized back
# - an invalid body -> 422 ProblemDetails produced by the Rust CORE (not a
#   language-side 400), proving validation is delegated to the core.
#
# Exit 0 = pass. Run with the binding-installed Ruby interpreter, e.g.
#     e2e/ergonomic/ruby/check.rb

require "json"
require "net/http"
require "open3"
require "timeout"

HERE = __dir__
PORT = 8000
LOG_PATH = File.join(HERE, ".server.log")

def post(payload)
  uri = URI("http://127.0.0.1:#{PORT}/users")
  req = Net::HTTP::Post.new(uri)
  req["Content-Type"] = "application/json"
  req.body = JSON.dump(payload)

  http = Net::HTTP.new(uri.host, uri.port)
  http.read_timeout = 5
  resp = http.request(req)
  [resp.code.to_i, resp.body]
rescue StandardError => e
  # Connection failed
  raise e
end

def spawn_server(log_file)
  Process.spawn(
    "ruby",
    File.join(HERE, "server.rb"),
    out: log_file,
    err: log_file,
    pgroup: true
  )
end

# True once the server answers a request, false while the port is still closed.
def bound?
  post(name: "warmup", age: 1)
  true
rescue Errno::ECONNREFUSED
  sleep(0.25)
  false
end

# Wait for the server to bind. Return the failure message, or nil once it answers.
def startup_failure(pid)
  60.times do
    _, status = Process.wait2(pid, Process::WNOHANG)
    return "server exited early rc=#{status.exitstatus}\n#{File.read(LOG_PATH)[0, 2500]}" if status
    return if bound?
  end

  "server never came up"
end

def valid_request_failure
  status, body = post(name: "Alice", age: 30)
  puts("VALID   -> #{status} #{body}")
  return if (200..299).cover?(status) && body.include?("Alice")

  "valid request did not return the typed DTO"
end

# The age is a string, not an integer.
def invalid_request_failure
  status, body = post(name: "Bob", age: "not-a-number")
  puts("INVALID -> #{status} #{body}")
  return if status == 422

  "invalid body expected 422 from the core, got #{status}"
end

# Terminate the process group, so the server's children go with it.
def stop_server(pid)
  Process.kill(-15, pid)
  begin
    Timeout.timeout(5) { Process.wait(pid) }
  rescue Timeout::Error
    Process.kill(-9, pid)
    Process.wait(pid)
  end

rescue Errno::ESRCH, Errno::ECHILD
  # Process already gone
end

def main
  log_file = File.open(LOG_PATH, "w")
  pid = spawn_server(log_file)
  failure = startup_failure(pid) || valid_request_failure || invalid_request_failure
  puts(failure ? "FAIL: #{failure}" : "ERGO SMOKE PASS (ruby)")
  failure ? 1 : 0
ensure
  stop_server(pid) if pid
  log_file&.close
end

exit(main)
