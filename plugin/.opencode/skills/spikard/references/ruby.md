<!--
AI-RULEZ :: GENERATED FILE — DO NOT EDIT
Content-Hash: blake3:db11106678809b0da1ecc8d005b5bab9642273697619725ee527fdc832980d2f
Source-Hash: blake3:051cb61099efe6e16e7a123b380aab28f8a49c84df257aaa0e1b27ba96cbb1ec
Schema-Version: v1
-->

# Ruby

```bash
gem install spikard dry-struct
```

Run a program with `ruby app.rb`. It listens on `http://127.0.0.1:8000`.

## Handler

<!-- example: ruby/hello-world/app -->

```ruby
require 'spikard'

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.get('/hello/{name}') do |name:|
  { message: "Hello, #{name}!" }
end

app.run
```

- `app.get`, `app.post`, `app.put`, `app.patch`, `app.delete`, `app.head` and `app.options` take the path and a block.
- A keyword of the block is a path parameter if the path has a segment of that name, else a required query parameter. Its value is a string.
- The return value, for example a Hash or a `Dry::Struct`, is the body of a 200 response. A Hash with the keys `:status_code`, `:content` and `:headers` sets the status and the headers.
- Return a list as the `:content` of such a Hash, not as the return value itself: `{status_code: 200, content: [{id: 1}], headers: {}}`.

## Validation

<!-- example: ruby/validation/app -->

```ruby
require 'dry-struct'
require 'spikard'

# The Dry::Types that the body class names.
module Types
  include Dry.Types()
end

# The body of a request to /orders.
class Order < Dry::Struct
  attribute :item, Types::String
  attribute :quantity, Types::Integer
end

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

# An invalid body gets a 422 response and never reaches the handler.
app.post('/orders', body: Order) do |order|
  order
end

app.run
```

The body is the positional parameter of the block. The core checks the names and the types of the attributes, not the constraints of a dry type, so check a range or a length in the handler and answer 422 yourself.

## Authentication

<!-- example: ruby/auth/app -->

```ruby
require 'spikard'

# Return an environment variable, or stop when it is not set.
def required_env(name)
  value = ENV.fetch(name, '')
  abort("set the #{name} environment variable") if value.empty?
  value
end

# The secret needs at least 32 bytes.
jwt = Spikard::JwtConfig.new(key: Spikard::JwtKeySourceSecret.new(secret: required_env('JWT_SECRET')))
api_key = Spikard::ApiKeyConfig.new(keys: [required_env('API_KEY')], header_name: 'x-api-key')
admins = Spikard::AuthorizationConfig.new(required_roles: ['admin'])

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.get('/account', middleware: { jwt_auth: jwt }) do
  { plan: 'free' }
end

app.get('/admin', middleware: { jwt_auth: jwt, authorization: admins }) do
  { users: 3 }
end

app.get('/report', middleware: { api_key_auth: api_key }) do
  { orders: 12 }
end

app.run
```

`middleware` also takes `cors`, `compression`, `body_limit`, `request_timeout`, `rate_limit` and `request_id`. An unknown key is an error.

## Configuration

Pass a `Spikard::ServerConfig` to the constructor, for example `Spikard::App.new(Spikard::ServerConfig.new(host: "0.0.0.0", port: 8080))`. `max_body_size` and `response_headers_timeout_ms` are options of the same class.

## Errors

<!-- example: ruby/error-handling/app -->

```ruby
require 'spikard'

ORDERS = { '1' => 'open', '2' => 'shipped' }.freeze

# Build a problem details response. A Hash with these three keys sets the status and the headers.
def problem(status, type, title, detail)
  {
    status_code: status,
    headers: { 'content-type' => 'application/problem+json' },
    content: { type: type, title: title, status: status, detail: detail }
  }
end

def not_found
  problem(404, 'https://example.com/problems/no-order', 'Order Not Found', 'There is no such order')
end

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.get('/orders/{order_id}') do |order_id:|
  status = ORDERS[order_id]
  status ? { status: status } : not_found
end

app.delete('/orders/{order_id}') do |order_id:|
  case ORDERS[order_id]
  when nil
    not_found
  when 'shipped'
    problem(
      409,
      'https://example.com/problems/order-shipped',
      'Order Already Shipped',
      'A shipped order cannot be cancelled'
    )
  else
    { status: 'cancelled' }
  end
end

app.run
```

## Tests

The application under test:

<!-- example: ruby/testing/app -->

```ruby
require 'dry-struct'
require 'spikard'

# The Dry::Types that the body class names.
module Types
  include Dry.Types()
end

# The body of a request to /sum.
class Numbers < Dry::Struct
  attribute :numbers, Types::Array.of(Types::Integer)
end

# The handler, which a test can call without a server.
module Calculator
  def self.add(payload)
    { sum: payload.numbers.sum }
  end
end

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.post('/sum', body: Numbers, &Calculator.method(:add))

app.run if $PROGRAM_NAME == __FILE__
```

The gem has a `Spikard::TestClient`, but it cannot be created for an application and has no method for HTTP routes. To test a route, start the program on a free port.

<!-- example: ruby/testing/test -->

```ruby
require 'json'
require 'net/http'
require 'rbconfig'
require 'socket'

# `app.rb` starts the server only when it is the program, so a test can load it.
require_relative '../app'

RSpec.describe Calculator do
  it 'adds the numbers' do
    expect(described_class.add(Numbers.new(numbers: [1, 2, 3]))).to(eq({ sum: 6 }))
  end

  describe 'over HTTP' do
    let(:port) do
      probe = TCPServer.new('127.0.0.1', 0)
      probe.addr[1].tap { probe.close }
    end

    around do |example|
      app = File.expand_path('../app.rb', __dir__)
      pid = Process.spawn({ 'PORT' => port.to_s }, RbConfig.ruby, app)
      wait_for_server
      example.run
    ensure
      Process.kill('KILL', pid)
      Process.wait(pid)
    end

    def wait_for_server(attempts: 300)
      TCPSocket.new('127.0.0.1', port).close
    rescue Errno::ECONNREFUSED
      raise if attempts.zero?

      sleep(0.1)
      attempts -= 1
      retry
    end

    it 'adds the numbers in the request body' do
      uri = URI("http://127.0.0.1:#{port}/sum")
      response = Net::HTTP.post(uri, JSON.generate({ numbers: [4, 5] }), 'content-type' => 'application/json')

      expect(response.code).to(eq('200'))
      expect(JSON.parse(response.body)).to(eq({ 'sum' => 9 }))
    end
  end

  it 'answers a request of the test client' do
    app = Spikard::App.new
    app.post('/sum', body: Numbers, &Calculator.method(:add))

    Spikard::TestClient.from_app(app) do |client|
      response = client.post('/sum', json: { numbers: [4, 5] })

      expect(response.status).to(eq(200))
      expect(response.json).to(eq({ 'sum' => 9 }))
    end
  end
end
```
