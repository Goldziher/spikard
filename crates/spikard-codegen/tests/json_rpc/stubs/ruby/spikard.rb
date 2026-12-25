# frozen_string_literal: true

# What a generated JSON-RPC project uses of `spikard`, without a server.
module Spikard
  class App
    attr_reader :handlers

    def initialize
      @handlers = {}
    end

    def post(path, **_options, &handler)
      @handlers[path] = handler
    end
  end
end
