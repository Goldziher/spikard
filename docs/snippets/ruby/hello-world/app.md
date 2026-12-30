```ruby
require 'spikard'

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.get('/hello/{name}') do |name:|
  { message: "Hello, #{name}!" }
end

app.run
```
