# frozen_string_literal: true

require "json"
require "net/http"
require "rbconfig"
require "socket"
require "timeout"

require_relative "../lib/spikard"

# A real server answers, so that the native extension and the Rust core take part.
RSpec.describe Spikard do
  before(:context) do
    probe = TCPServer.new("127.0.0.1", 0)
    @port = probe.addr[1]
    probe.close
    server = File.expand_path("support/app_server.rb", __dir__)
    @pid = Process.spawn({"SPIKARD_SERVER_PORT" => nil}, RbConfig.ruby, server, @port.to_s)
    Timeout.timeout(20) do
      TCPSocket.new("127.0.0.1", @port).close
    rescue Errno::ECONNREFUSED
      raise "the server exited before it accepted a connection" if Process.wait(@pid, Process::WNOHANG)

      sleep(0.1)
      retry
    end
  end

  after(:context) do
    Process.kill("KILL", @pid)
    Process.wait(@pid)
  rescue Errno::ESRCH, Errno::ECHILD
    # The server had already exited, which the hook above reports.
  end

  def request(verb, path, body: nil, headers: {})
    type = {get: Net::HTTP::Get, post: Net::HTTP::Post, put: Net::HTTP::Put, delete: Net::HTTP::Delete}.fetch(verb)
    message = type.new(path, headers)
    if body
      message.body = JSON.generate(body)
      message["content-type"] = "application/json"
    end

    Net::HTTP.start("127.0.0.1", @port) { |http| http.request(message) }
  end

  def json(response)
    JSON.parse(response.body)
  end

  def error_locations(response)
    json(response).fetch("errors").map { |error| error.fetch("loc") }
  end

  it "takes a JWT key source variant in a JwtConfig" do
    key = Spikard::JwtKeySourceSecret.new(secret: "a" * 32)

    expect { Spikard::JwtConfig.new(key: key) }.not_to(raise_error)
  end

  it "gives the handler the body as the Dry::Struct" do
    response = request(:post, "/users", body: {name: "Ada", age: 36})

    expect(response.code).to(eq("200"))
    expect(json(response)).to(eq({"class" => "User", "user" => {"name" => "Ada", "age" => 36}}))
  end

  {
    "misses an attribute" => {name: "Ada"},
    "has a value of the wrong type" => {name: "Ada", age: "old"}
  }.each do |reason, body|
    it "rejects a body that #{reason}" do
      response = request(:post, "/users", body: body)

      expect(response.code).to(eq("422"))
      expect(error_locations(response)).to(eq([%w[body age]]))
    end
  end

  it "answers a 422 with the exported problem code" do
    response = request(:post, "/users", body: {name: "Ada"})
    code = Spikard::ProblemCode::VALIDATION_ERROR

    expect(Integer(response.code)).to(eq(Spikard::ProblemCode::STATUS.fetch(code)))
    expect(json(response).values_at("code", "type")).to(eq([code, Spikard::ProblemCode::TYPE_URI.fetch(code)]))
  end

  it "converts a typed path value and the structs inside an Array" do
    response = request(:put, "/users/7", body: {name: "Ada", age: 36})

    expect(response.code).to(eq("200"))
    expect(json(response)).to(eq([{"name" => "Ada", "age" => 36}, {"id" => 7}]))
  end

  it "rejects a path value that does not have the type in the path" do
    response = request(:put, "/users/seven", body: {name: "Ada", age: 36})

    expect(response.code).to(eq("422"))
    expect(error_locations(response)).to(eq([%w[path id]]))
  end

  it "binds path and query values to keywords" do
    response = request(:get, "/items/7?tag=a&limit=3")

    expect(response.code).to(eq("200"))
    expect(json(response)).to(eq({"id" => "7", "tag" => "a", "limit" => "3"}))
  end

  it "keeps the default of a keyword that the request leaves out" do
    expect(json(request(:get, "/items/7?tag=a"))).to(eq({"id" => "7", "tag" => "a", "limit" => 10}))
  end

  it "rejects a request without a required keyword" do
    response = request(:get, "/items/7")

    expect(response.code).to(eq("422"))
    expect(error_locations(response)).to(eq([%w[query tag]]))
  end

  it "gives a DELETE handler the body, then the request" do
    response = request(:delete, "/users/7", body: {name: "Ada", age: 36})

    expect(response.code).to(eq("200"))
    expect(json(response)).to(eq({"name" => "Ada", "method" => "DELETE", "id" => 7}))
  end

  it "validates a declared body that the handler does not take" do
    expect(request(:delete, "/unread/7", body: {name: "Ada", age: 36}).code).to(eq("200"))
    expect(error_locations(request(:delete, "/unread/7", body: {name: "Ada"}))).to(eq([%w[body age]]))
  end

  it "gives a handler the headers and cookies in the request" do
    response = request(:get, "/session", headers: {"X-Request-Source" => "cli", "Cookie" => "session=abc"})

    expect(response.code).to(eq("200"))
    expect(json(response)).to(eq({"source" => "cli", "session" => "abc"}))
  end

  it "gives a described keyword its value from the query, a header or a cookie" do
    headers = {"X-API-Key" => "secret", "X-Trace" => "abc", "Cookie" => "session=s-123"}
    response = request(:get, "/described/7?limit=5&tag=new", headers: headers)

    expect(response.code).to(eq("200"))
    expect(json(response)).to(
      eq({"id" => 7, "limit" => 5, "api_key" => "secret", "x_trace" => "abc", "session" => "s-123", "tag" => "new"})
    )
  end

  it "gives a described keyword its default when the request has no value" do
    first = json(request(:get, "/described/7", headers: {"X-API-Key" => "secret"}))
    second = json(request(:get, "/described/7", headers: {"X-API-Key" => "secret"}))

    expect(first.values_at("limit", "session", "tag")).to(eq([10, "anonymous", "own"]))
    expect([first, second].map { |body| body.fetch("x_trace") }).to(all(start_with("trace-")))
    expect(first.fetch("x_trace")).not_to(eq(second.fetch("x_trace")))
  end

  {
    "a query value over the maximum" => ["/described/7?limit=101", {}, %w[query limit]],
    "a path value under the minimum" => ["/described/0", {}, %w[path id]],
    "a cookie that is too short" => ["/described/7", {"Cookie" => "session=a"}, %w[cookie session]]
  }.each do |form, (path, headers, location)|
    it "answers 422 to #{form}" do
      response = request(:get, path, headers: {"X-API-Key" => "secret"}.merge(headers))

      expect(response.code).to(eq("422"))
      expect(error_locations(response)).to(include(location))
    end
  end

  it "answers 422 to a request without a required header" do
    response = request(:get, "/described/7")

    expect(response.code).to(eq("422"))
    expect(error_locations(response)).to(include(%w[headers x-api-key]))
  end

  it "sends the status, headers and content of an envelope" do
    response = request(:get, "/teapot")

    expect([response.code, response["x-kind"], response.body]).to(eq(["418", "teapot", "short and stout"]))
  end

  it "reads back a header and a cookie that are set on a response" do
    response = Spikard::Response.new(headers: {"x-id" => "1"})
    response.set_header("x-kind", "response")
    response.set_cookie("session", "abc", false, true)

    expect(response.headers).to(
      eq({"x-id" => "1", "x-kind" => "response", "set-cookie" => "session=abc; HttpOnly"})
    )
  end

  it "replaces a cookie whose header name has another casing" do
    response = Spikard::Response.new(headers: {"Set-Cookie" => "session=old"})
    response.set_cookie("session", "new", false, false)

    expect(response.headers).to(eq({"set-cookie" => "session=new"}))
  end

  it "sends the header and the cookie that are set on a response" do
    response = request(:get, "/response")

    expect([response.code, response["x-kind"]]).to(eq(%w[201 response]))
    expect(response["set-cookie"]).to(eq("session=abc; Max-Age=60; Path=/; Secure; HttpOnly; SameSite=Lax"))
    expect(json(response)).to(eq({"created" => true}))
  end

  it "keeps nulls and nested arrays and converts a struct inside a Hash" do
    response = request(:get, "/nested")

    expect(response.code).to(eq("200"))
    expect(json(response)).to(
      eq([1, nil, [2, [nil, "a"]], {"owner" => {"name" => "Ada", "age" => 36}, "team" => nil}])
    )
  end

  it "converts the structs in the content of an envelope" do
    response = request(:get, "/accepted")

    expect(response.code).to(eq("202"))
    expect(json(response)).to(eq({"users" => [{"name" => "Ada", "age" => 36}]}))
  end

  it "answers a fixed problem when a handler raises and keeps running" do
    response = request(:get, "/raise")

    expect(response.code).to(eq("500"))
    expect(json(response)).to(include("status" => 500, "detail" => "The server failed to process the request"))
    expect(response.body).not_to(include("refused"))
    expect(request(:get, "/items/7?tag=a").code).to(eq("200"))
  end
end
