```ruby
require "spikard"

app = Spikard::App.new

# `order_id` comes from the path; every other keyword is a required query parameter.
app.get("/orders/{order_id:int}") do |order_id:, details:|
  { id: Integer(order_id), details: details }
end
```
