# frozen_string_literal: true

# Serve the project that `spikard generate openapi` wrote. The handlers are in api/handlers.rb.

require_relative 'api/handlers'

APP.config({ port: Integer(ENV.fetch('PORT', '8000')) }).run
