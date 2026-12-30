# frozen_string_literal: true

# Handlers for the Payments API of `testing_data/openapi_schemas`: every payment exists.

require_relative "routes"

module Handlers
  module_function

  def create_payment(_body)
    nil
  end

  def get_payment(payment_id:)
    Payment.new(kind: "card", amount: 1, payer: { name: "Ada" })
  end
end

APP = Routes.create_app(Handlers)

APP.run if $PROGRAM_NAME == __FILE__
