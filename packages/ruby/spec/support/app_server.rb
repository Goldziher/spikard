# frozen_string_literal: true

# The application that spec/spikard_spec.rb starts and sends requests to.

require "dry-struct"

require_relative "../../lib/spikard"

module Types
  include Dry.Types()
end

class User < Dry::Struct
  attribute :name, Types::Strict::String
  attribute :age, Types::Strict::Integer
  attribute? :nickname, Types::Strict::String
end

app = Spikard::App.new(config: {port: Integer(ARGV.fetch(0))})

app.post("/users", body: User) do |user|
  {class: user.class.name, user: user.to_h}
end

app.put("/users/{id:int}", body: User) { |user, id:| [user, {id: id}] }

app.get("/items/{id}") { |id:, tag:, limit: 10| {id: id, tag: tag, limit: limit} }

app.get("/teapot") { {status_code: 418, content: "short and stout", headers: {"x-kind" => "teapot"}} }

app.get("/nested") { [1, nil, [2, [nil, "a"]], {owner: User.new(name: "Ada", age: 36), team: nil}] }

app.get("/accepted") { {status_code: 202, content: {users: [User.new(name: "Ada", age: 36)]}, headers: {}} }

app.get("/response") do
  response = Spikard::Response.new(content: JSON.generate({created: true}), status_code: 201)
  response.set_header("x-kind", "response")
  response.set_cookie("session", "abc", true, true, 60, nil, "/", "Lax")
  response
end

app.get("/raise") { raise ArgumentError, "refused" }

app.get("/session") do |request|
  {source: request["headers"]["x-request-source"], session: request["cookies"]["session"]}
end

app.delete("/users/{id:int}", body: User) do |user, request, id:|
  {name: user.name, method: request["method"], id: id}
end

app.route("DELETE", "/unread/{id:int}", body: User) { |id:| {id: id} }

app.run
