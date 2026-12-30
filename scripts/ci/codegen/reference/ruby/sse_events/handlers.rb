# frozen_string_literal: true

# Handlers for testing_data/asyncapi_schemas/sse_events.yaml: every channel sends one event.

require_relative 'routes'

# Send one event on every channel.
module Handlers
  module_function

  def user_notifications(stream)
    one(stream)
  end

  def system_events(stream)
    one(stream)
  end

  def analytics_events(stream)
    one(stream)
  end

  def order_updates(stream)
    one(stream)
  end

  def status_page(stream)
    one(stream)
  end

  def one(stream)
    [Spikard::SseEvent.new(id: '1', data: { parameters: stream.path_params })]
  end
end

APP = Routes.create_app(Handlers)

APP.run if $PROGRAM_NAME == __FILE__
