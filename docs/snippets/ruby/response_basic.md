```ruby
require "spikard"

app = Spikard::App.new

app.get("/health") do
  { status: "ok" } # a plain hash is a 200 JSON response
end

app.post("/jobs") do
  { status_code: 202, content: { id: 1 }, headers: { "location" => "/jobs/1" } }
end
```
