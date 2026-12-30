# frozen_string_literal: true

require "dry-struct"
require "json"
require "open3"
require "rbconfig"

require_relative "../../lib/spikard"

RSpec.describe Spikard::App do
  let(:app) { described_class.new }

  %i[get post put patch delete head options trace connect].each do |verb|
    it "registers a handler with ##{verb}" do
      handler = proc { |id:| {id: id} }

      expect(app.public_send(verb, "/#{verb}/{id}", &handler)).to(be(handler))
      expect { app.into_router }.not_to(raise_error)
    end
  end

  it "registers a handler with #route" do
    handler = proc { |removal, request, id:| [removal, request, id] }

    expect(app.route("DELETE", "/items/{id}", body: Hash, &handler)).to(be(handler))
    expect { app.into_router }.not_to(raise_error)
  end

  %w[GET HEAD OPTIONS TRACE CONNECT].each do |verb|
    it "raises ArgumentError for a body on #{verb}" do
      expect { app.route(verb, "/items", body: Hash) { {} } }
        .to(raise_error(ArgumentError, %r{Failed to register route #{verb} /items: #{verb} takes no body}))
    end
  end

  [0, -1, 1.5, "4"].each do |workers|
    it "raises ArgumentError for #{workers.inspect} workers" do
      expect { described_class.new(workers: workers) }
        .to(raise_error(ArgumentError, "workers must be a positive Integer, got #{workers.inspect}"))
    end
  end

  it "registers a Method object" do
    expect { app.add_route("GET", "/length", "text".method(:length)) }.not_to(raise_error)
  end

  it "raises ArgumentError for an unknown middleware key" do
    expect { app.get("/items", middleware: {corz: nil}) { {} } }
      .to(raise_error(ArgumentError, %r{Failed to register route GET /items: Unsupported route middleware.*corz}))
  end

  it "raises ArgumentError for an unsupported HTTP method" do
    expect { app.route("FETCH", "/items") { {} } }
      .to(raise_error(ArgumentError, /Unsupported HTTP method: "FETCH"/))
  end

  {
    "no parameter" => [proc { }, [], []],
    "one parameter" => [proc { |first| first }, %i[request], %i[body]],
    "two parameters" => [proc { |first, second| [first, second] }, %i[request], %i[body request]],
    "a Symbol" => [:to_h.to_proc, %i[request], %i[body]],
    "only keywords" => [proc { |id:| id }, [], []],
    "only a splat" => [proc { |*all| all }, [], []]
  }.each do |form, (handler, without_body, with_body)|
    it "passes a handler with #{form} the positional arguments that it declares" do
      arguments = [nil, Hash].map do |body|
        Spikard::Introspection.introspect(handler, "POST", "/items/{id}", body).arguments
      end

      expect(arguments).to(eq([without_body, with_body]))
    end
  end

  it "derives the body schema of a Dry::Struct" do
    item = Class.new(Dry::Struct) do
      attribute(:name, Dry::Types["strict.string"])
      attribute?(:count, Dry::Types["strict.integer"])
    end

    expect(Spikard::Introspection.derive_json_schema(item)).to(
      eq(
        {
          "type" => "object",
          "properties" => {"name" => {"type" => "string"}, "count" => {"type" => "integer"}},
          "required" => ["name"]
        }
      )
    )
  end

  it "derives the schema of nested structs, optional types and unions" do
    party = Class.new(Dry::Struct) { attribute(:name, Dry::Types["strict.string"]) }
    item = Class.new(Dry::Struct) do
      attribute(:payer, party)
      attribute?(:note, Dry::Types["strict.string"].optional)
      attribute?(:reference, Dry::Types["strict.string"] | Dry::Types["strict.integer"])
    end

    party_schema = {"type" => "object", "properties" => {"name" => {"type" => "string"}}, "required" => ["name"]}

    expect(Spikard::Introspection.derive_json_schema(item).fetch("properties")).to(
      eq(
        {
          "payer" => party_schema,
          "note" => {"anyOf" => [{"type" => "null"}, {"type" => "string"}]},
          "reference" => {"anyOf" => [{"type" => "string"}, {"type" => "integer"}]}
        }
      )
    )
  end

  # Runs in its own process, because this file loads dry-struct. `require` rejects the gem there, so
  # the result does not depend on what is installed.
  it "loads and registers a route without dry-struct" do
    lib_dir = File.expand_path("../../lib", __dir__)
    script = <<~RUBY
      module RejectDryStruct
        def require(name)
          raise LoadError, "cannot load such file -- \#{name}" if name.start_with?("dry")

          super
        end
      end
      Object.prepend(RejectDryStruct)
      require "spikard"
      app = Spikard::App.new
      app.post("/items", body: Hash) { |item| item }
      app.into_router
      print(defined?(Dry).inspect)
    RUBY
    output, status = Open3.capture2e(RbConfig.ruby, "-I", lib_dir, "-e", script)

    expect(status).to(be_success, output)
    expect(output).to(end_with("nil"))
  end
end
