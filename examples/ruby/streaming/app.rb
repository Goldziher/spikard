# frozen_string_literal: true

# An application with a WebSocket route and a server-sent events route.

# region: app
require 'spikard'

APP = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

# Send every text and binary message back.
APP.websocket('/echo') do |socket|
  socket.each { |message| socket.write(message) }
end

# Count from the event after the last one that the client got.
APP.sse('/count') do |stream|
  start = stream.last_event_id.to_i
  Enumerator.new do |events|
    (start + 1..start + 3).each do |number|
      events << Spikard::SseEvent.new(data: { number: number }, event: 'count', id: number.to_s)
    end
  end
end

APP.run if $PROGRAM_NAME == __FILE__
# endregion
