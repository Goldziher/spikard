```ruby
require "spikard"

app = Spikard::App.new

app.get("/hello/{name}") do |name:|
  {message: "Hello, #{name}!"}
end

app.run
```
