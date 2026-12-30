# frozen_string_literal: true

require_relative '../../spec_helper'

RSpec.describe 'error-handling' do
  it 'returns a known order' do
    response = start.request('GET', '/orders/1')

    expect(response.code).to(eq('200'))
    expect(JSON.parse(response.body)).to(eq({ 'status' => 'open' }))
  end

  it 'answers an unknown order with a not found problem' do
    response = start.request('GET', '/orders/9')

    expect(response.code).to(eq('404'))
    expect(response['content-type']).to(eq('application/problem+json'))
    expect(JSON.parse(response.body)).to(
      eq(
        {
          'type' => 'https://example.com/problems/no-order',
          'title' => 'Order Not Found',
          'status' => 404,
          'detail' => 'There is no such order'
        }
      )
    )
  end

  it 'answers the cancellation of a shipped order with a conflict' do
    server = start

    conflict = server.request('DELETE', '/orders/2')
    expect(conflict.code).to(eq('409'))
    expect(conflict['content-type']).to(eq('application/problem+json'))
    expect(JSON.parse(conflict.body)).to(
      eq(
        {
          'type' => 'https://example.com/problems/order-shipped',
          'title' => 'Order Already Shipped',
          'status' => 409,
          'detail' => 'A shipped order cannot be cancelled'
        }
      )
    )

    cancelled = server.request('DELETE', '/orders/1')
    expect(cancelled.code).to(eq('200'))
    expect(JSON.parse(cancelled.body)).to(eq({ 'status' => 'cancelled' }))
  end
end
