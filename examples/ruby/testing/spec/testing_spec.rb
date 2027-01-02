# frozen_string_literal: true

# region: test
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

    # region: client
    Spikard::TestClient.from_app(app) do |client|
      response = client.post('/sum', json: { numbers: [4, 5] })

      expect(response.status).to(eq(200))
      expect(response.json).to(eq({ 'sum' => 9 }))
    end
    # endregion
  end
end
# endregion
