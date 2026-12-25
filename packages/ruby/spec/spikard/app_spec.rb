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

  it "registers a handler for a route builder" do
    builder = Spikard::RouteBuilder.new(:Get, "/items")

    expect(app.register_route(builder, -> (_request) { {} })).to(be(app))
    expect { app.into_router }.not_to(raise_error)
  end

  it "registers a Method object" do
    expect { app.add_route("GET", "/length", "text".method(:length)) }.not_to(raise_error)
  end

  it "raises ArgumentError for an unknown middleware key" do
    expect { app.get("/items", middleware: {corz: nil}) { {} } }
      .to(raise_error(ArgumentError, %r{Failed to register route GET /items: Unsupported route middleware.*corz}))
  end

  it "raises ArgumentError for an unsupported HTTP method" do
    expect { app.route("/items", method: "FETCH") { {} } }
      .to(raise_error(ArgumentError, /Unsupported HTTP method: "FETCH"/))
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
