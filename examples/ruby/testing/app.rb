# frozen_string_literal: true

# An application whose handlers can be tested directly.

# region: app
require "dry-struct"
require "spikard"

module Types
  include Dry.Types()
end

class Numbers < Dry::Struct
  attribute :numbers, Types::Array.of(Types::Integer)
end

module Calculator
  def self.add(payload)
    {sum: payload.numbers.sum}
  end
end

app = Spikard::App.new

app.post("/sum", body: Numbers, &Calculator.method(:add))

app.run if $PROGRAM_NAME == __FILE__
# endregion
