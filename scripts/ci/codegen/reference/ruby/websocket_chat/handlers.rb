# frozen_string_literal: true

# Handlers for testing_data/asyncapi_schemas/websocket_chat.json: every channel sends back what a client sends.

require_relative 'routes'

# Echo every channel.
module Handlers
  module_function

  def chat(socket)
    echo(socket)
  end

  def notifications(socket)
    echo(socket)
  end

  def presence(socket)
    echo(socket)
  end

  def echo(socket)
    socket.each { |message| socket.write(message) }
  end
end

APP = Routes.create_app(Handlers)

APP.run if $PROGRAM_NAME == __FILE__
