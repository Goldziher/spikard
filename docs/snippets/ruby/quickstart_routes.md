```ruby
require "dry-struct"
require "spikard"

module Types
  include Dry.Types()
end

class User < Dry::Struct
  attribute :id, Types::Integer
  attribute :name, Types::String
end

app = Spikard::App.new

app.get("/users/{id:int}") do |id:|
  { id: Integer(id), name: "Alice" }
end

app.post("/users", body: User) do |user|
  user
end

app.run # listens on 127.0.0.1:8000
```
