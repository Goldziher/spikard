# frozen_string_literal: true

require_relative "../../lib/spikard"

RSpec.describe Spikard::ParamBase do
  [Spikard::Query, Spikard::Body, Spikard::Path, Spikard::Header, Spikard::Cookie].each do |param|
    it "gives #{param} a default from a value or a factory" do
      expect(param.new(default: 1).get_default).to(eq(1))
      expect(param.new(default_factory: -> { 2 }).get_default).to(eq(2))
      expect(param.new.has_default?).to(be(false))
    end
  end

  it "rejects a default together with a factory" do
    expect { described_class.new(default: 1, default_factory: -> { 2 }) }.to(raise_error(ArgumentError))
  end
end
