# frozen_string_literal: true

require_relative '../../spec_helper'

RSpec.describe 'openapi' do
  it 'passes a valid order to the handler' do
    response = start.request('POST', '/orders', body: JSON.generate({ item: 'tea', quantity: 2 }))

    expect(response.code).to(eq('201'))
    expect(JSON.parse(response.body)).to(eq({ 'item' => 'tea', 'total' => 6 }))
  end

  it 'refuses an order that does not match the document' do
    response = start.request('POST', '/orders', body: JSON.generate({ item: 'tea', quantity: 'two' }))

    expect(response.code).to(eq('422'))
    problem = JSON.parse(response.body)
    expect(problem['title']).to(eq('Request Validation Failed'))
    errors = problem['errors'].map { |error| error.values_at('loc', 'type') }
    expect(errors).to(eq([[%w[body quantity], 'int_parsing']]))
  end

  it 'answers malformed JSON with 400' do
    response = start.request('POST', '/orders', body: '{"item":')

    expect(response.code).to(eq('400'))
    expect(JSON.parse(response.body)['detail']).to(eq('Invalid JSON in request body'))
  end
end
