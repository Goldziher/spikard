# The application that test/spikard/app_requests_test.exs starts and sends requests to. The argument
# is the port.

alias Spikard.{
  ApiKeyConfig,
  App,
  AuthorizationConfig,
  CompressionConfig,
  CorsConfig,
  JwtConfig,
  JwtKeySource,
  RateLimitConfig,
  Request,
  Response,
  ResponseHeaders,
  ServerConfig
}

[port] = System.argv()
{:ok, _started} = Application.ensure_all_started(:jason)

json = fn content -> %{"status_code" => 200, "content" => content, "headers" => %{}} end

order_schema = %{
  "type" => "object",
  "properties" => %{"sku" => %{"type" => "string"}, "quantity" => %{"type" => "integer"}},
  "required" => ["sku", "quantity"]
}

parameters_schema = %{
  "type" => "object",
  "properties" => %{
    "id" => %{"type" => "integer", "source" => "path"},
    "limit" => %{"type" => "integer", "source" => "query"},
    "x_request_source" => %{"type" => "string", "source" => "header"},
    "session" => %{"type" => "string", "source" => "cookie"}
  },
  "required" => ["id", "limit", "x_request_source", "session"]
}

echo_body = fn request -> json.(%{body: request.body, raw_body: request.raw_body}) end

show_request = fn request ->
  json.(%{
    id: Request.path_param(request, "id"),
    tag: Request.query_param(request, "tag"),
    source: Request.header(request, "x-request-source"),
    session: Request.cookie(request, "session"),
    method: request.method,
    path: request.path
  })
end

show_context = fn request ->
  json.(%{
    claims: request.claims,
    request_id: request.request_id,
    validated_params: request.validated_params,
    headers_multi: request.headers_multi
  })
end

app =
  App.new(config: %ServerConfig{port: String.to_integer(port)})
  |> App.get("/items/{id}", show_request)
  |> App.post("/orders", echo_body, body: order_schema)
  |> App.delete("/orders", echo_body, body: order_schema)
  |> App.get("/checked/{id}", fn _request -> json.("accepted") end, params: parameters_schema)
  |> App.route(:put, "/limited", echo_body, middleware: [body_limit: 16])
  |> App.get("/guarded", fn _request -> json.("guarded") end,
    middleware: [api_key_auth: %ApiKeyConfig{keys: ["route-key"], header_name: "X-Route-Key"}, request_id: true]
  )
  |> App.get("/token", show_request,
    middleware: [jwt_auth: %JwtConfig{key: JwtKeySource.secret("a-secret-of-at-least-32-bytes-for-tests")}]
  )
  |> App.get("/context", show_context, middleware: [request_id: true])
  |> App.get("/context/{id}", show_context,
    params: parameters_schema,
    middleware: [jwt_auth: %JwtConfig{key: JwtKeySource.secret("a-secret-of-at-least-32-bytes-for-tests")}]
  )
  |> App.get("/role", show_request,
    middleware: [
      jwt_auth: %JwtConfig{key: JwtKeySource.secret("a-secret-of-at-least-32-bytes-for-tests")},
      authorization: %AuthorizationConfig{required_roles: ["admin"]}
    ]
  )
  |> App.get("/rate", show_request, middleware: [rate_limit: %RateLimitConfig{requests: 1, period_ms: 60_000, burst: 1}])
  |> App.get("/cors", show_request, middleware: [cors: %CorsConfig{allowed_origins: ["https://example.com"]}])
  |> App.get("/compressed", show_request, middleware: [compression: %CompressionConfig{min_size: 0}])
  |> App.get("/response", fn _request ->
    %Response{status_code: 201, content: ~s({"created": true}), headers: %{"x-kind" => "response"}}
  end)
  |> App.get("/headers", fn _request ->
    %Response{status_code: 201, content: ~s({"created": true})}
    |> ResponseHeaders.set_header("x-kind", "response")
    |> ResponseHeaders.set_cookie("session", "abc", max_age: 60, path: "/", secure: true, http_only: true, same_site: "Lax")
  end)
  |> App.get("/invalid", fn _request -> %{"content" => "no status"} end)
  |> App.get("/raise", fn _request -> raise "refused" end)
  |> App.get("/throw", fn _request -> throw(:refused) end)
  |> App.get("/exit", fn _request -> exit(:refused) end)

# The output shows the reason of a failed start.
:ok = App.run(app)
