# frozen_string_literal: true

# A request body checked against a Dry::Struct.

# region: app
require 'dry-struct'
require 'spikard'

# The Dry::Types that the body class names.
module Types
  include Dry.Types()
end

# The body of a request to /orders.
class Order < Dry::Struct
  attribute :item, Types::String
  attribute :quantity, Types::Integer
end

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

# An invalid body gets a 422 response and never reaches the handler.
app.post('/orders', body: Order) do |order|
  order
end

app.run
# endregion
