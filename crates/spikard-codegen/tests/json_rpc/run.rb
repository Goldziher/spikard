# frozen_string_literal: true

# Send the messages of the second argument to the project in the first one, and print the answers.
require 'json'

$LOAD_PATH.unshift(File.join(__dir__, 'stubs/ruby'))
project, messages, mode = ARGV
require File.expand_path('api/handlers', project)

class Implemented
  def ping = 'pong'
  def repeat(params) = params.text
  def deny = raise Routes::JsonRpcError.new(-32_001, 'Denied', { reason: 'test' })
  def crash = raise 'a secret'
  def note(_params) = nil
end

$stderr = File.open(File::NULL, 'w')
app = mode == 'implemented' ? Routes.create_app(Implemented.new) : APP
answers = JSON.parse(messages).map do |message|
  response = app.handlers.fetch('/rpc').call(message)
  response[:content].nil? ? { status: response[:status_code] } : response[:content]
end

puts(JSON.generate(answers))
