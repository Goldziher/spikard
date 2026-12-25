```ruby
require "dry-struct"
require "spikard"

module Types
  include Dry.Types()
end

class Payment < Dry::Struct
  attribute :id, Types::String
  attribute :amount, Types::Float
end

app = Spikard::App.new

# An invalid body gets a 422 response and never reaches the block.
app.post("/payments", body: Payment) do |payment|
  payment
end
```
