```ruby
require "spikard"

app = Spikard::App.new

rate_limit = Spikard::RateLimitConfig.new(per_second: 10, burst: 20)

app.get("/reports", middleware: { request_id: true, request_timeout: 5, rate_limit: rate_limit }) do
  { status: "ok" }
end
```
