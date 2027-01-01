# frozen_string_literal: true

require_relative "../../lib/spikard"

RSpec.describe Spikard::Query do
  [described_class, Spikard::Header, Spikard::Cookie].each do |param|
    it "gives #{param} a default from a value or a factory" do
      expect(param.new(default: 1).get_default).to(eq(1))
      expect(param.new(default_factory: -> { 2 }).get_default).to(eq(2))
      expect(param.new.has_default?).to(be(false))
    end

    it "rejects a default together with a factory for #{param}" do
      expect { param.new(default: false, default_factory: -> { true }) }.to(raise_error(ArgumentError))
    end
  end

  it "takes no default for a path parameter" do
    expect { Spikard::Path.new(default: 1) }.to(raise_error(ArgumentError))
  end

  describe "introspection" do
    let(:handler) { proc { |id:, limit:, api_key: nil| [id, limit, api_key] } }

    def bindings(params, path: "/items/{id}")
      Spikard::Introspection.introspect(handler, "GET", path, nil, params).bindings
    end

    it "reads each keyword from the source of its description" do
      params = {limit: described_class.new(default: 10), api_key: Spikard::Header.new(header_alias: "X-API-Key")}

      expect(bindings(params).map { |binding| [binding.name, binding.source, binding.key, binding.schema] }).to(
        eq(
          [
            ["id", "path", "id", {"type" => "string"}],
            ["limit", "query", "limit", {"type" => "integer"}],
            ["api_key", "header", "x-api-key", {"type" => "string"}]
          ]
        )
      )
    end

    it "keeps the path converter away from a header with the keyword of a path parameter" do
      params = {id: Spikard::Header.new(header_alias: "x-id", default: 10)}

      expect(bindings(params, path: "/items/{id:int}").first.schema).to(eq({"type" => "integer"}))
    end

    it "takes the type from the values of an enum" do
      params = {limit: described_class.new(default: 10, schema: {enum: [10, 20]})}

      expect(bindings(params)[1].schema).to(eq({"enum" => [10, 20], "type" => "integer"}))
    end

    it "does not read a $ref inside an example as a reference" do
      params = {limit: described_class.new(schema: {type: "string", examples: [{"$ref" => "#literal"}]})}

      expect { bindings(params) }.not_to(raise_error)
    end

    it "takes one type from listed numbers and nil" do
      params = {limit: described_class.new(default: 1, schema: {enum: [1, 2.5, nil]})}

      expect(bindings(params)[1].schema["type"]).to(eq("number"))
    end

    {
      "a name that is no keyword" => [{other: described_class.new}, "/items", /no keyword of the handler/],
      "a plain value" => [{limit: 1}, "/items", /must be a Spikard::Query/],
      "a Path that the path does not name" => [{limit: Spikard::Path.new}, "/items", /does not name it/],
      "a query value with the name of a path parameter" => [
        {id: described_class.new},
        "/{id}",
        /parameter of that name/
      ],
      "a header alias with an underscore" => [
        {api_key: Spikard::Header.new(header_alias: "a_b")},
        "/",
        /cannot contain _/
      ],
      "two values with one name" => [{api_key: Spikard::Header.new(header_alias: "Limit")}, "/", /both read/],
      "a converter and a schema without a type" => [
        {id: Spikard::Path.new(schema: {minimum: 1})},
        "/{id:int}",
        /must state its type/
      ],
      "a header that is an array" => [{api_key: Spikard::Header.new(default: [])}, "/", /cannot be an array/],
      "a cookie that is an array" => [
        {api_key: Spikard::Cookie.new(schema: {type: "array"})},
        "/",
        /cannot be an array/
      ],
      "a header whose array type is a Symbol" => [
        {api_key: Spikard::Header.new(schema: {type: :array})},
        "/",
        /cannot be an array/
      ],
      "a schema with a local $ref" => [
        {
          limit: described_class.new(schema: {"$ref" => "#/$defs/positive", "$defs" => {"positive" => {minimum: 1}}})
        },
        "/items",
        /local \$ref/
      ],
      "a type list with more than strings" => [
        {limit: described_class.new(schema: {type: %w[integer null]})},
        "/items",
        /must state one type/
      ],
      "an enum of mixed types" => [
        {limit: described_class.new(schema: {enum: [1, "two"]})},
        "/items",
        /must state one type/
      ],
      "an array of nullable items" => [
        {limit: described_class.new(schema: {type: "array", items: {type: %w[integer null]}})},
        "/items",
        /must state one type/
      ],
      "a composed schema whose default is a number" => [
        {limit: described_class.new(default: 10, schema: {allOf: [{minimum: 1}]})},
        "/items",
        /must state the type of the default/
      ],
      "a path value that is an array" => [
        {id: Spikard::Path.new(schema: {type: "array", items: {type: "integer"}})},
        "/{id}",
        /cannot be an array/
      ],
      "an object" => [{limit: described_class.new(schema: {type: "object"})}, "/items", /must state one type/],
      "an array of arrays" => [
        {limit: described_class.new(schema: {type: "array", items: {type: "array"}})},
        "/items",
        /must state one type/
      ],
      "an array of nullable items whose type is a Symbol" => [
        {limit: described_class.new(schema: {type: :array, items: {type: %w[integer null]}})},
        "/items",
        /must state one type/
      ],
      "a composed schema of numbers" => [
        {limit: described_class.new(schema: {anyOf: [{type: "integer"}, {type: "null"}]})},
        "/items",
        /must state one type/
      ]
    }.each do |form, (params, path, message)|
      it "rejects #{form}" do
        expect { bindings(params, path: path) }.to(raise_error(ArgumentError, message))
      end
    end

    {
      "an allOf with a member that allows text only" => {allOf: [{type: "string"}, {type: %w[string integer]}]},
      "a $ref among annotation data" => {:type => "string", "x-metadata" => {"$ref" => "#literal"}},
      "an array of integers" => {type: "array", items: {type: "integer"}},
      "an array without items" => {type: "array"},
      "a scalar type written as a Symbol" => {type: :integer}
    }.each do |form, schema|
      it "accepts #{form}" do
        expect { bindings({limit: described_class.new(schema: schema)}, path: "/items") }.not_to(raise_error)
      end
    end
  end
end
