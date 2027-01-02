# frozen_string_literal: true

# The Ruby app for the stream workloads. README.md lists the endpoints.

require 'spikard'

app = Spikard::App.new
# The number of streams that have not ended. Each stream has a thread of its own.
lock = Mutex.new
open_streams = 0

app.sse('/streams/sse') do |context|
  query = context.query_params
  stream, count, interval_ms, size = %w[stream events interval_ms bytes].map { |name| Integer(query.fetch(name)) }
  text = 'x' * size
  Enumerator.new do |events|
    lock.synchronize { open_streams += 1 }
    begin
      count.times do |sequence|
        sleep(interval_ms / 1000.0) if sequence.positive? && interval_ms.positive?
        data = { 'stream' => stream, 'sequence' => sequence, 'text' => text }
        events << Spikard::SseEvent.new(data: data, event: 'token', id: sequence.to_s)
      end
    ensure
      lock.synchronize { open_streams -= 1 }
    end
  end
end

# As in the generated benchmark app, the route builder is private in the gem.
builder = Spikard.const_get(:RouteBuilder).new('Get', '/streams/sse/open')
app.send(:register_route, builder, lambda do |_request|
  { status_code: 200, content: lock.synchronize { open_streams }, headers: { 'content-type' => 'application/json' } }
end)

app.websocket('/streams/websocket') do |socket|
  socket.each { |message| socket.send_json(JSON.parse(message)) }
end

app.config(Spikard::ServerConfig.new(host: '127.0.0.1', port: Integer(ENV.fetch('PORT'))))
app.run
