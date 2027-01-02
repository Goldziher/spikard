# frozen_string_literal: true

require "dry-struct"
require "json"
require "net/http"
require "timeout"

require "spikard"

# Schema derivation, parameter binding, handler forms and error responses, against the server that
# TestClient runs in this process.
RSpec.describe Spikard::App do
  around { |example| Timeout.timeout(30) { example.run } }

  let(:app) { described_class.new }

  # The values that each call of a recording handler got.
  let(:calls) { [] }

  def serve(&requests)
    Spikard::TestClient.from_app(app) do |client|
      uri = URI(client.base_url)
      Net::HTTP.start(uri.host, uri.port, &requests)
    end
  end

  def post_json(http, path, body)
    http.post(path, JSON.generate(body), "content-type" => "application/json")
  end

  def error_locations(response)
    expect(response.code).to(eq("422"))
    JSON.parse(response.body).fetch("errors").map { |error| error.fetch("loc") }
  end

  describe "the schema of a Dry::Struct body" do
    let(:person) do
      party = Class.new(Dry::Struct) { attribute(:name, Dry::Types["strict.string"]) }

      Class.new(Dry::Struct) do
        attribute(:age, Dry::Types["strict.integer"])
        attribute(:score, Dry::Types["strict.float"])
        attribute(:active, Dry::Types["strict.bool"])
        attribute(:tags, Dry::Types["strict.array"])
        attribute(:meta, Dry::Types["strict.hash"])
        attribute(:note, Dry::Types["strict.string"].optional)
        attribute(:payer, party)
        attribute?(:nickname, Dry::Types["strict.string"])
      end
    end

    let(:valid) do
      {age: 36, score: 1.5, active: false, tags: ["a"], meta: {"k" => 1}, note: nil, payer: {name: "Ada"}}
    end

    before do
      seen = calls
      app.post("/people", body: person) do |body|
        seen << body
        body
      end
    end

    it "accepts each type and an omitted optional attribute, and hydrates the struct" do
      serve do |http|
        response = post_json(http, "/people", valid)

        expect(response.code).to(eq("200"))
        expect(JSON.parse(response.body)).to(eq(JSON.parse(JSON.generate(valid))))
      end

      expect(calls.map(&:class)).to(eq([person]))
      expect(calls.first.payer.name).to(eq("Ada"))
    end

    {
      "a fraction for an integer" => [:age, 36.5],
      "text for a number" => [:score, "1.5"],
      "text for a boolean" => [:active, "false"],
      "an object for an array" => [:tags, {}],
      "an array for an object" => [:meta, []],
      "a number for a nullable string" => [:note, 1],
      "a number for an optional string" => [:nickname, 1]
    }.each do |form, (attribute, value)|
      it "answers 422 to #{form} without calling the handler" do
        serve do |http|
          response = post_json(http, "/people", valid.merge(attribute => value))

          expect(error_locations(response)).to(include(["body", attribute.to_s]))
        end

        expect(calls).to(be_empty)
      end
    end

    it "locates a missing attribute of a nested struct" do
      serve do |http|
        response = post_json(http, "/people", valid.merge(payer: {}))

        expect(error_locations(response)).to(include(%w[body payer name]))
      end

      expect(calls).to(be_empty)
    end
  end

  describe "parameter binding" do
    let(:params) do
      {
        id: Spikard::Path.new(schema: {type: "integer"}),
        ratio: Spikard::Query.new(schema: {type: "number"}),
        tag: Spikard::Query.new(schema: {type: "array", items: {type: "integer"}}),
        debug: Spikard::Query.new(default: false),
        user_agent: Spikard::Header.new,
        x_retry_count: Spikard::Header.new(schema: {type: "integer"}),
        visits: Spikard::Cookie.new(schema: {type: "integer"})
      }
    end

    let(:headers) { {"User-Agent" => "spec-agent", "X-Retry-Count" => "2", "Cookie" => "visits=9"} }

    before do
      seen = calls
      # rubocop:disable-next Metrics/ParameterLists
      app.get("/typed/{id}", params: params) do |id:, ratio:, tag:, user_agent:, x_retry_count:, visits:, debug:|
        seen << true
        {
          id: id,
          ratio: ratio,
          tag: tag,
          debug: debug,
          user_agent: user_agent,
          x_retry_count: x_retry_count,
          visits: visits
        }
      end
    end

    it "converts each value from its source to the type of its schema or default" do
      serve do |http|
        response = http.get("/typed/7?ratio=0.25&tag=1&tag=2&debug=true", headers)

        expect(response.code).to(eq("200"))
        expect(JSON.parse(response.body)).to(
          eq(
            {
              "id" => 7,
              "ratio" => 0.25,
              "tag" => [1, 2],
              "debug" => true,
              "user_agent" => "spec-agent",
              "x_retry_count" => 2,
              "visits" => 9
            }
          )
        )
      end
    end

    it "binds one query value of an array parameter as an array" do
      serve do |http|
        response = http.get("/typed/7?ratio=1.5&tag=3", headers)

        expect(JSON.parse(response.body).values_at("tag", "debug")).to(eq([[3], false]))
      end
    end

    {
      "a path value" => ["/typed/seven?ratio=1.5&tag=1", {}, %w[path id]],
      "a query number" => ["/typed/7?ratio=half&tag=1", {}, %w[query ratio]],
      "a query array item" => ["/typed/7?ratio=1.5&tag=x", {}, %w[query tag]],
      "a query boolean" => ["/typed/7?ratio=1.5&tag=1&debug=maybe", {}, %w[query debug]],
      "a header" => ["/typed/7?ratio=1.5&tag=1", {"X-Retry-Count" => "two"}, %w[headers x-retry-count]],
      "a cookie" => ["/typed/7?ratio=1.5&tag=1", {"Cookie" => "visits=many"}, %w[cookie visits]]
    }.each do |form, (path, override, location)|
      it "answers 422 to #{form} of the wrong type without calling the handler" do
        serve do |http|
          expect(error_locations(http.get(path, headers.merge(override)))).to(include(location))
        end

        expect(calls).to(be_empty)
      end
    end

    {
      "User-Agent" => %w[headers user-agent],
      "X-Retry-Count" => %w[headers x-retry-count],
      "Cookie" => %w[cookie visits]
    }.each do |header, location|
      it "answers 422 to a request without the required #{header}" do
        serve do |http|
          request = Net::HTTP::Get.new("/typed/7?ratio=1.5&tag=1", headers)
          request.delete(header)

          expect(error_locations(http.request(request))).to(include(location))
        end

        expect(calls).to(be_empty)
      end
    end

    it "takes a path keyword from the path when the query has the same name" do
      app.get("/owners/{owner}") { |owner:| {owner: owner} }

      serve do |http|
        expect(JSON.parse(http.get("/owners/ada?owner=eve").body)).to(eq({"owner" => "ada"}))
      end
    end
  end

  describe "handler forms" do
    it "serves a Method object, binding its keywords" do
      items = Class.new do
        def show(request, id:, view: "short")
          {method: request["method"], id: id, view: view}
        end
      end
      app.add_route("GET", "/items/{id}", items.new.method(:show))

      serve do |http|
        response = http.get("/items/7?view=full")

        expect(JSON.parse(response.body)).to(eq({"method" => "GET", "id" => "7", "view" => "full"}))
      end
    end

    it "serves a lambda that takes the body" do
      handler = -> (body) { {received: body} }
      app.post("/echo", body: Hash, &handler)

      serve do |http|
        response = post_json(http, "/echo", {a: [1, nil]})

        expect(JSON.parse(response.body)).to(eq({"received" => {"a" => [1, nil]}}))
      end
    end

    # The wrapper has no asynchronous handler form. A handler blocks its worker thread until it has the result.
    it "answers with the result that a handler waits for from another thread" do
      app.get("/later") do
        result = Thread::Queue.new
        Thread.new do
          sleep(0.05)
          result << "done"
        end
        {value: result.pop}
      end

      serve do |http|
        expect(JSON.parse(http.get("/later").body)).to(eq({"value" => "done"}))
      end
    end
  end

  describe "the response to a handler that fails" do
    let(:code) { Spikard::ProblemCode::INTERNAL_SERVER_ERROR }

    def expect_internal_error(response)
      expect(response.code).to(eq("500"))
      expect(response["content-type"]).to(start_with("application/problem+json"))
      expect(JSON.parse(response.body)).to(
        include(
          "status" => 500,
          "code" => code,
          "type" => Spikard::ProblemCode::TYPE_URI.fetch(code),
          "detail" => "The server failed to process the request"
        )
      )
    end

    it "hides the class and message of the exception and writes them to the error output" do
      error = Class.new(KeyError)
      stub_const("SpecLookupError", error)
      app.get("/fail") { raise error, "token-1234" }

      serve do |http|
        response = nil

        expect { response = http.get("/fail") }.to(output(/token-1234 \(SpecLookupError\)/).to_stderr)
        expect_internal_error(response)
        expect(response.body).not_to(include("token-1234"))
        expect(response.body).not_to(include("SpecLookupError"))
      end
    end

    {
      "returns a value that JSON cannot hold" => [-> { {ratio: Float::NAN} }, /GeneratorError/],
      "returns an envelope with an invalid status" => [
        -> { {status_code: "teapot", content: nil, headers: {}} },
        /invalid response/
      ]
    }.each do |form, (result, message)|
      it "is the same problem when the handler #{form}" do
        app.get("/fail") { result.call }

        serve do |http|
          response = nil

          expect { response = http.get("/fail") }.to(output(message).to_stderr)
          expect_internal_error(response)
        end
      end
    end
  end
end
