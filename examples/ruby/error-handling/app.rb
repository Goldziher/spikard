# frozen_string_literal: true

# Failures answered as RFC 9457 problem details.

# region: app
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
# endregion
