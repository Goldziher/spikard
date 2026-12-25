```ruby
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

app.post("/orders/{order_id:int}", body: Order) do |order, order_id:|
  { id: Integer(order_id), item: order.item, quantity: order.quantity }
end
```
