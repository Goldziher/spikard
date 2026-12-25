```ruby
require "spikard"

app = Spikard::App.new

app.get("/users/{id:int}") do |id:|
  { id: Integer(id), name: "Alice" }
end

app.run # listens on 127.0.0.1:8000
```
