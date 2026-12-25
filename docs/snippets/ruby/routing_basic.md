```ruby
require "spikard"

app = Spikard::App.new

app.get("/health") do
  { status: "ok" }
end

app.delete("/users/{id:int}") do |id:|
  { deleted: Integer(id) }
end
```
