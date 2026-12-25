# frozen_string_literal: true

# The user's file of the project for testing_data/openapi_schemas/user_crud.yaml, with every operation
# implemented. The tests of the project have to pass with it.

require_relative "routes"

# The operations.
module Handlers
  NIL = "00000000-0000-0000-0000-000000000000"

  module_function

  def user(id, name = "Ada")
    User.new(id: id, email: "ada@example.com", name: name, role: "user", status: "active")
  end

  def list_users
    {data: [user(NIL)]}
  end

  def create_user(body)
    user(NIL, body.name)
  end

  def get_user_by_id(user_id:)
    user(user_id)
  end

  def update_user(body, user_id:)
    user(user_id, body.attributes.fetch(:name, "Ada"))
  end

  def delete_user(**)
    nil
  end

  def get_user_profile(user_id:)
    UserProfile.new(userId: user_id)
  end

  def update_user_profile(body, user_id:)
    UserProfile.new(userId: user_id, **body.attributes.slice(:bio))
  end

  def login(_body)
    AuthToken.new(accessToken: "an-opaque-token", expiresIn: 60)
  end

  def logout
    nil
  end
end

required = lambda do |variable|
  value = ENV.fetch(variable, "")
  raise KeyError, "set the environment variable #{variable}" if value.empty?

  value
end

# What the runtime needs to check credentials, from the environment.
SECURITY = Routes::Security.new(
  bearer_auth: Spikard::JwtAuthConfig.new(
    enabled: true,
    algorithm: "HS256",
    leeway: 0,
    secret: required.call("BEARER_AUTH_JWT_SECRET")
  )
)

APP = Routes.create_app(Handlers, SECURITY)

APP.run if $PROGRAM_NAME == __FILE__
