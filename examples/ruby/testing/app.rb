# frozen_string_literal: true

# An application whose handlers can be tested directly.

# region: app
require 'dry-struct'
require 'spikard'

# The Dry::Types that the body class names.
module Types
  include Dry.Types()
end

# The body of a request to /sum.
class Numbers < Dry::Struct
  attribute :numbers, Types::Array.of(Types::Integer)
end

# The handler, which a test can call without a server.
module Calculator
  def self.add(payload)
    { sum: payload.numbers.sum }
  end
end

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.post('/sum', body: Numbers, &Calculator.method(:add))

app.run if $PROGRAM_NAME == __FILE__
# endregion
