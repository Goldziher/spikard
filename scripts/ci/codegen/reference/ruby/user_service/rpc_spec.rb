# frozen_string_literal: true

# The generated dispatcher of `user_service.json`, served by the package.

require 'json'
require 'net/http'
require 'rbconfig'
require 'socket'

RSpec.describe 'the JSON-RPC application' do
  let(:user_id) { '550e8400-e29b-41d4-a716-446655440000' }

  # The application has no way to stop, so it runs in a process of its own.
  before(:context) do
    @port = TCPServer.open('127.0.0.1', 0) { |server| server.addr[1] }
    handlers = File.join(__dir__, 'handlers')
    program = 'APP.config({port: Integer(ARGV.fetch(0))}).run'
    @application = Process.spawn(RbConfig.ruby, '-r', handlers, '-e', program, @port.to_s)
    wait_until_it_listens(@port)
  end

  after(:context) do
    if @application
      Process.kill('KILL', @application)
      Process.wait(@application)
    end
  end

  def wait_until_it_listens(port)
    deadline = Process.clock_gettime(Process::CLOCK_MONOTONIC) + 30
    begin
      TCPSocket.new('127.0.0.1', port).close
    rescue SystemCallError
      @application = nil if Process.wait(@application, Process::WNOHANG)
      raise 'the application ended before it accepted connections' unless @application
      raise if Process.clock_gettime(Process::CLOCK_MONOTONIC) > deadline

      sleep(0.05)
      retry
    end
  end

  def send_message(message)
    url = URI("http://127.0.0.1:#{@port}/rpc")
    Net::HTTP.post(url, JSON.generate(message), 'content-type' => 'application/json')
  end

  def call(method, params)
    response = send_message({ jsonrpc: '2.0', id: 1, method: method, params: params })
    expect(response.code).to(eq('200'))
    JSON.parse(response.body)
  end

  it 'answers with a result' do
    expect(call('users.getById', { userId: user_id }).fetch('result')).to(include('id' => user_id, 'name' => 'Ada'))
  end

  it 'answers with errors' do
    unknown = { userId: '00000000-0000-4000-8000-000000000001' }
    expect(call('users.getById', unknown).dig('error', 'code')).to(eq(-32_001))
    expect(call('users.getById', {}).dig('error', 'code')).to(eq(-32_602))
    expect(call('users.missing', {}).dig('error', 'code')).to(eq(-32_601))
  end

  it 'locates an error in the params, whatever their values say' do
    user = { name: 'has invalid type for :user violates has invalid type for :name violates', email: 123,
             password: 'abcdefgh1' }
    expect(call('users.create', { user: user }).dig('error', 'data', 'errors', 0, 'loc')).to(eq(%w[body user email]))
  end

  it 'locates a refused value before an absent one' do
    failure = call('users.update', { updates: 'none' }).dig('error', 'data', 'errors', 0)
    expect(failure.values_at('type', 'loc')).to(eq(['value_error', %w[body updates]]))
  end

  it 'does not answer a notification' do
    response = send_message({ jsonrpc: '2.0', method: 'users.getById', params: { userId: user_id } })
    expect(response.code).to(eq('204'))
  end
end
