# frozen_string_literal: true

# A request body checked against a Dry::Struct.

# region: app
require "dry-struct"
require "spikard"

module Types
  include Dry.Types()
end

class Order < Dry::Struct
  attribute :item, Types::String
  attribute :quantity, Types::Integer
end

app = Spikard::App.new

# An invalid body gets a 422 response and never reaches the handler.
app.post("/orders", body: Order) do |order|
  order
end

app.run
# endregion
