# frozen_string_literal: true

# Per-route authentication with a JWT, a role and an API key.

# region: app
require 'spikard'

# Return an environment variable, or stop when it is not set.
def required_env(name)
  value = ENV.fetch(name, '')
  abort("set the #{name} environment variable") if value.empty?
  value
end

# The secret needs at least 32 bytes.
jwt = Spikard::JwtConfig.new(key: Spikard::JwtKeySourceSecret.new(secret: required_env('JWT_SECRET')))
api_key = Spikard::ApiKeyConfig.new(keys: [required_env('API_KEY')], header_name: 'x-api-key')
admins = Spikard::AuthorizationConfig.new(required_roles: ['admin'])

app = Spikard::App.new(config: { port: Integer(ENV.fetch('PORT', '8000')) })

app.get('/account', middleware: { jwt_auth: jwt }) do
  { plan: 'free' }
end

app.get('/admin', middleware: { jwt_auth: jwt, authorization: admins }) do
  { users: 3 }
end

app.get('/report', middleware: { api_key_auth: api_key }) do
  { orders: 12 }
end

app.run

# endregion
