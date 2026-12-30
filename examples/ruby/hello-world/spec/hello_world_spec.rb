# frozen_string_literal: true

require_relative '../../spec_helper'

RSpec.describe 'hello-world' do
  it 'greets the name in the path' do
    response = start.request('GET', '/hello/Ada')

    expect(response.code).to(eq('200'))
    expect(JSON.parse(response.body)).to(eq({ 'message' => 'Hello, Ada!' }))
  end

  it 'answers an unknown path with 404' do
    response = start.request('GET', '/goodbye')

    expect(response.code).to(eq('404'))
    expect(response.body.to_s).not_to(include('Hello'))
  end
end
