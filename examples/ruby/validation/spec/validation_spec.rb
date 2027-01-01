# frozen_string_literal: true

require_relative '../../spec_helper'

# region: problem-codes
require 'spikard'

# Say what a client does about the `code` member of a problem document.
def next_step(code)
  case code
  when Spikard::ProblemCode::VALIDATION_ERROR then 'correct the listed fields'
  when Spikard::ProblemCode::RATE_LIMITED then 'wait, then send the request again'
  else 'report the failure'
  end
end
# endregion

RSpec.describe 'validation' do
  it 'passes a valid order to the handler' do
    response = start.request('POST', '/orders', body: JSON.generate({ item: 'tea', quantity: 2 }))

    expect(response.code).to(eq('200'))
    expect(JSON.parse(response.body)).to(eq({ 'item' => 'tea', 'quantity' => 2 }))
  end

  it 'reports every invalid field' do
    response = start.request('POST', '/orders', body: JSON.generate({ quantity: 'two' }))

    expect(response.code).to(eq('422'))
    problem = JSON.parse(response.body)
    expect(next_step(problem['code'])).to(eq('correct the listed fields'))
    expect(problem['title']).to(eq('Request Validation Failed'))
    expect(problem['detail']).to(eq('2 validation errors in request'))
    expect(problem['errors'].map { |error| error.values_at('loc', 'type') }).to(
      contain_exactly(
        [%w[body item], 'missing'],
        [%w[body quantity], 'int_parsing']
      )
    )
  end

  it 'answers malformed JSON with 400' do
    response = start.request('POST', '/orders', body: '{"item":')

    expect(response.code).to(eq('400'))
    expect(JSON.parse(response.body)['detail']).to(eq('Invalid JSON in request body'))
  end
end
