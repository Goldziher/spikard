# frozen_string_literal: true

# region: test
require 'json'

# `app.rb` starts the server only when it is the program, so a test can load it.
require_relative '../app'

RSpec.describe 'The streaming example' do
  it 'echoes on the WebSocket' do
    Spikard::TestClient.from_app(APP) do |client|
      socket = client.websocket('/echo')
      socket.send_text('hello')

      expect(socket.receive_text).to(eq('hello'))
    end
  end

  it 'counts on in the event stream' do
    Spikard::TestClient.from_app(APP) do |client|
      event = client.sse('/count', 'last-event-id' => '4').first

      expect(event.id).to(eq('5'))
      expect(JSON.parse(event.data)).to(eq({ 'number' => 5 }))
    end
  end
end
# endregion
