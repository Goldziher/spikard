# frozen_string_literal: true

require "jwt"
require "open3"
require "securerandom"

require_relative "../../spec_helper"

RSpec.describe "auth" do
  let(:jwt_secret) { SecureRandom.hex(32) }
  let(:api_key) { SecureRandom.hex(32) }
  let(:server) { start({"JWT_SECRET" => jwt_secret, "API_KEY" => api_key}) }

  def bearer(secret, *roles)
    claims = {sub: "ada", exp: Time.now.to_i + 60, roles: roles}
    {"authorization" => "Bearer #{JWT.encode(claims, secret, "HS256")}"}
  end

  def title(response)
    JSON.parse(response.body)["title"]
  end

  it "passes a valid token to the handler" do
    response = server.request("GET", "/account", headers: bearer(jwt_secret))

    expect(response.code).to(eq("200"))
    expect(JSON.parse(response.body)).to(eq({"plan" => "free"}))
  end

  it "rejects a missing or forged token" do
    missing = server.request("GET", "/account")
    expect(missing.code).to(eq("401"))
    expect(title(missing)).to(eq("Missing or invalid Authorization header"))

    forged = server.request("GET", "/account", headers: bearer(SecureRandom.hex(32), "admin"))
    expect(forged.code).to(eq("401"))
    expect(title(forged)).to(eq("JWT validation failed"))
  end

  it "requires the admin role on the admin route" do
    denied = server.request("GET", "/admin", headers: bearer(jwt_secret, "member"))
    expect(denied.code).to(eq("403"))
    expect(title(denied)).to(eq("Insufficient permissions"))

    allowed = server.request("GET", "/admin", headers: bearer(jwt_secret, "admin"))
    expect(allowed.code).to(eq("200"))
    expect(JSON.parse(allowed.body)).to(eq({"users" => 3}))
  end

  it "requires the API key on the report route" do
    missing = server.request("GET", "/report")
    expect(missing.code).to(eq("401"))
    expect(title(missing)).to(eq("Missing API key"))

    wrong = server.request("GET", "/report", headers: {"x-api-key" => "wrong"})
    expect(wrong.code).to(eq("401"))
    expect(title(wrong)).to(eq("Invalid API key"))

    response = server.request("GET", "/report", headers: {"x-api-key" => api_key})
    expect(response.code).to(eq("200"))
    expect(JSON.parse(response.body)).to(eq({"orders" => 12}))
  end

  it "does not start without a secret" do
    output, status = Open3.capture2e({"JWT_SECRET" => nil, "API_KEY" => nil}, RbConfig.ruby, app_path)

    expect(status.exitstatus).to(eq(1))
    expect(output).to(include("JWT_SECRET"))
  end
end
