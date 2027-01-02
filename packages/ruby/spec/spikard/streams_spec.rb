# frozen_string_literal: true

require "json"
require "timeout"

require_relative "../../lib/spikard"

# WebSocket and server-sent event routes against a real server.
# rubocop:disable-next RSpec/DescribeClass
RSpec.describe "The stream routes of Spikard::App" do
  around { |example| Timeout.timeout(30) { example.run } }

  def ticker(app)
    app.sse("/ticks/{name}") do |stream|
      Enumerator.new do |events|
        start = stream.last_event_id.to_i
        ((start + 1)..(start + 3)).each do |number|
          events <<
            Spikard::SseEvent.new(
              data: {name: stream.path_params["name"], number: number},
              event: "tick",
              id: number.to_s,
              retry: 500
            )
        end
      end
    end
  end

  it "checks the stream routes in into_router" do
    valid = Spikard::App.new.websocket("/chat") { |_socket| nil }.sse("/ticks") { |_stream| [] }
    expect { valid.into_router }.not_to(raise_error)

    %i[websocket sse].each do |kind|
      app = Spikard::App.new.public_send(kind, "/old/:id") { |_connection| nil }
      expect { app.into_router }.to(raise_error(RuntimeError, /uses the old syntax/))
    end
  end

  it "sends events with type, ID, data and retry" do
    app = Spikard::App.new
    ticker(app)
    Spikard::TestClient.from_app(app) do |client|
      events = client.sse("/ticks/a").first(3)
      expect(events.map { |event| [event.event, event.id, event.retry] })
        .to(eq([["tick", "1", 500], ["tick", "2", 500], ["tick", "3", 500]]))
      expect(JSON.parse(events.first.data)).to(eq("name" => "a", "number" => 1))
    end
  end

  it "gives concurrent clients their own stream, and resumes after Last-Event-ID" do
    app = Spikard::App.new
    ticker(app)
    Spikard::TestClient.from_app(app) do |client|
      first = Thread.new { client.sse("/ticks/a").first(3) }
      second = Thread.new { client.sse("/ticks/b", "last-event-id" => "7").first(3) }
      expect(first.value.map { |event| JSON.parse(event.data)["name"] }).to(eq(%w[a a a]))
      expect(second.value.map(&:id)).to(eq(%w[8 9 10]))
    end
  end

  it "stops the producer when the client disconnects" do
    stopped = Thread::Queue.new
    disconnected = Thread::Queue.new
    app = Spikard::App.new
    app.sse("/quiet", on_disconnect: -> (_stream) { disconnected << true }) do |_stream|
      Enumerator.new do |events|
        events << Spikard::SseEvent.new(data: 1)
        sleep
      ensure
        stopped << true
      end
    end

    Spikard::TestClient.from_app(app) do |client|
      expect(client.sse("/quiet").first).not_to(be_nil)
      expect(stopped.pop(timeout: 10)).to(be(true))
      expect(disconnected.pop(timeout: 10)).to(be(true))
    end
  end

  it "echoes text and binary messages and pushes its own" do
    app = Spikard::App.new
    app.websocket("/echo") do |socket|
      socket.send_text("welcome")
      socket.each { |message| socket.write(message) }
    end

    Spikard::TestClient.from_app(app) do |client|
      socket = client.websocket("/echo")
      expect(socket.receive_text).to(eq("welcome"))
      socket.send_text("hello")
      expect(socket.receive_text).to(eq("hello"))
      socket.send_binary("\x00\x01\xff".b)
      expect(socket.receive_bytes).to(eq("\x00\x01\xff".b))
    end
  end

  it "closes with the code of the handler" do
    app = Spikard::App.new
    app.websocket("/bye") { |socket| socket.close(4001, "done") }
    Spikard::TestClient.from_app(app) do |client|
      socket = client.websocket("/bye")
      expect(socket.receive).to(be_nil)
      expect([socket.close_code, socket.close_reason]).to(eq([4001, "done"]))
    end
  end

  it "tells the handler the close code of the client" do
    closed = Thread::Queue.new
    app = Spikard::App.new
    app.websocket("/chat") do |socket|
      socket.each { |_message| nil }
      closed << [socket.close_code, socket.close_reason]
    end

    Spikard::TestClient.from_app(app) do |client|
      client.websocket("/chat").close(4002, "leaving")
      expect(closed.pop(timeout: 10)).to(eq([4002, "leaving"]))
    end
  end

  it "does not upgrade a path without a route" do
    Spikard::TestClient.from_app(Spikard::App.new) do |client|
      expect { client.websocket("/echo") }.to(raise_error(RuntimeError))
    end
  end

  describe "the threads of the connections" do
    let(:threads_class) { Spikard.const_get(:StreamThreads) }
    let(:connections) { Thread::Queue.new }

    def connection(finished, over)
      request = JSON.generate(request: {}, connection_id: "1")
      Object.new.tap do |stub|
        stub.define_singleton_method(:route) { 0 }
        stub.define_singleton_method(:request) { request }
        stub.define_singleton_method(:wait_closed) { over.pop }
        stub.define_singleton_method(:finish) { finished << true }
        stub.define_singleton_method(:close) { |code, _reason| finished << code }
      end
    end

    def route(&handler)
      Spikard.const_get(:StreamRoute).new(kind: "websocket", path: "/", handler: handler, on_disconnect: nil)
    end

    it "finishes a connection whose handler exits its thread" do
      finished = Thread::Queue.new
      over = Thread::Queue.new
      threads = threads_class.new(connections, [route { |_socket| Thread.exit }])
      connections << connection(finished, over)

      expect([finished.pop(timeout: 10), finished.pop(timeout: 10)]).to(eq([true, 1011]))
      over << true
      threads.stop
    end

    it "joins a supervisor that starts while it stops" do
      started = Thread::Queue.new
      supervisors = []
      slow = Class.new(threads_class) do
        define_method(:supervise) do |connection, route|
          supervisor = super(connection, route)
          supervisors << supervisor
          started << true
          sleep(0.2)
          supervisor
        end

        private(:supervise)
      end

      threads = slow.new(connections, [route { |_socket| sleep }])
      connections << connection(Thread::Queue.new, Thread::Queue.new)
      started.pop

      threads.stop

      expect(supervisors.map(&:alive?)).to(eq([false]))
    end
  end

  it "sends requests and gets problem responses from the test client" do
    app = Spikard::App.new
    app.get("/greeting") { {message: "hello"} }

    Spikard::TestClient.from_app(app) do |client|
      found = client.get("/greeting")
      missing = client.get("/missing")

      expect([found.status, found.json]).to(eq([200, {"message" => "hello"}]))
      expect(missing.status).to(eq(404))
      expect(missing.headers["content-type"]).to(eq("application/problem+json"))
    end
  end
end
