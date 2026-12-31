defmodule Spikard.AppTest do
  use ExUnit.Case, async: true

  alias Spikard.{
    ApiKeyConfig,
    App,
    AuthorizationConfig,
    CompressionConfig,
    CorsConfig,
    JsonRpcMethodInfo,
    JwtConfig,
    JwtKeySource,
    RateLimitConfig,
    Request,
    ResponseHeaders,
    ServerConfig
  }

  # Functions with `@doc false`: other modules of the package call them, applications do not.
  @internal %{App => [], Request => [from_native: 1], ResponseHeaders => []}

  @verbs [:get, :post, :put, :patch, :delete, :head, :options, :connect, :trace]
  @verbs_with_body [:post, :put, :patch, :delete]

  # No test here sends a request.
  @handler &Function.identity/1

  # The public API. A change here is a change of the API and belongs in the changelog.
  @app_functions [
    __struct__: 0,
    __struct__: 1,
    child_spec: 1,
    config: 2,
    connect: 3,
    connect: 4,
    delete: 3,
    delete: 4,
    get: 3,
    get: 4,
    head: 3,
    head: 4,
    into_router: 1,
    new: 0,
    new: 1,
    options: 3,
    options: 4,
    patch: 3,
    patch: 4,
    post: 3,
    post: 4,
    put: 3,
    put: 4,
    route: 4,
    route: 5,
    run: 1,
    start_link: 1,
    trace: 3,
    trace: 4
  ]

  test "the functions of Spikard.App are the ones of the snapshot" do
    assert Enum.sort(App.__info__(:functions)) == @app_functions
  end

  test "the package has one App module" do
    apps = Enum.filter(package_modules(), &(&1 |> Module.split() |> List.last() == "App"))

    assert apps == [App]
  end

  for module <- [App, Request, ResponseHeaders] do
    test "every public function of #{inspect(module)} has a spec and a doc" do
      definitions = definitions(unquote(module))
      {:ok, specs} = Code.Typespec.fetch_specs(unquote(module))
      undocumented = for {name, arity, _defaults, doc} <- definitions, not is_map(doc), do: {name, arity}

      # A function with default arguments has one definition and one more function for each default.
      functions = for {name, arity, defaults, _doc} <- definitions, count <- (arity - defaults)..arity, do: {name, count}

      refute definitions == []
      assert Enum.sort(functions) == public_functions(unquote(module))
      assert Enum.map(definitions, fn {name, arity, _defaults, _doc} -> {name, arity} end) -- Enum.map(specs, &elem(&1, 0)) == []
      assert undocumented == @internal[unquote(module)]
    end
  end

  test "no exported function is a decorator" do
    decorators =
      for module <- package_modules(),
          {name, arity} <- module.module_info(:exports),
          name |> Atom.to_string() |> String.ends_with?("_decorator"),
          do: {module, name, arity}

    assert decorators == []
  end

  test "the handler argument is Spikard.Request" do
    refute Code.ensure_loaded?(Spikard.Conn)
    assert Code.ensure_loaded?(Request)
  end

  test "each verb registers one route and the router accepts them" do
    app = Enum.reduce(@verbs, App.new(), &apply(App, &1, [&2, "/#{&1}", fn _request -> %{} end]))

    assert length(app.registrations) == length(@verbs)
    assert App.into_router(app) == :ok
  end

  test "route takes the method as its second argument" do
    app = Enum.reduce(@verbs, App.new(), &App.route(&2, &1, "/#{&1}", @handler))

    assert length(app.registrations) == length(@verbs)
    assert Enum.all?(app.registrations, fn {ref, handler} -> is_reference(ref) and handler == @handler end)
    assert App.into_router(app) == :ok
  end

  test "a handler is a function of one argument" do
    for handler <- [self(), fn -> %{} end, nil] do
      assert_raise FunctionClauseError, fn -> App.route(App.new(), :get, "/items", handler) end
    end
  end

  test "an unknown method is an error" do
    for method <- [:fetch, "GET", nil] do
      assert_raise ArgumentError, ~r/unknown HTTP method/, fn -> App.route(App.new(), method, "/items", @handler) end
    end
  end

  test "the methods with a body accept a declared body, as a map or as JSON text" do
    for verb <- @verbs_with_body, schema <- [%{"type" => "object"}, ~s({"type": "object"})] do
      app = apply(App, verb, [App.new(), "/items", @handler, [body: schema]])
      assert App.into_router(app) == :ok
    end
  end

  test "a declared body is an error on the other methods" do
    for verb <- @verbs -- @verbs_with_body, option <- [:body, :files] do
      message = "#{inspect(verb)} /items cannot declare #{inspect(option)}: the method does not accept a body"
      register = fn -> apply(App, verb, [App.new(), "/items", @handler, [{option, %{"type" => "object"}}]]) end

      assert_raise ArgumentError, message, register
      assert %App{} = apply(App, verb, [App.new(), "/items", @handler, [{option, nil}]])
    end
  end

  test "every option of a route is accepted" do
    schema = %{"type" => "object", "properties" => %{}}

    middleware = [
      api_key_auth: %ApiKeyConfig{keys: ["key"]},
      authorization: %AuthorizationConfig{required_roles: ["admin"]},
      body_limit: 1_024,
      compression: %CompressionConfig{},
      cors: %CorsConfig{},
      jwt_auth: %JwtConfig{key: JwtKeySource.secret("a-secret-of-at-least-32-bytes-for-tests")},
      openrpc_spec: %{"name" => "items.create"},
      rate_limit: %RateLimitConfig{},
      request_id: true,
      request_timeout: 5
    ]

    options = [
      body: schema,
      files: %{"avatar" => %{"required" => true}},
      params: schema,
      response: schema,
      handler_name: "create_item",
      jsonrpc_method: %JsonRpcMethodInfo{method_name: "items.create"}
    ]

    for middleware <- [middleware, Map.new(middleware)] do
      app = App.post(App.new(), "/items", @handler, [{:middleware, middleware} | options])
      assert [{ref, _handler}] = app.registrations
      assert is_reference(ref)
      assert App.into_router(app) == :ok
    end
  end

  test "an unknown option is an error that names it" do
    assert_raise ArgumentError, ~r/:bodyy/, fn -> App.post(App.new(), "/items", @handler, bodyy: %{}) end
    assert_raise ArgumentError, ~r/:cross/, fn -> App.post(App.new(), "/items", @handler, middleware: [cross: %CorsConfig{}]) end
    assert_raise ArgumentError, ~r/:port/, fn -> App.new(port: 80) end
  end

  test "JSON text that does not parse is an error" do
    assert_raise ArgumentError, fn -> App.post(App.new(), "/items", @handler, body: "{") end
  end

  test "new takes the configuration" do
    config = %ServerConfig{port: 9_000}

    assert App.new(config: config) == App.config(App.new(), config)
  end

  test "an invalid option raises an error that names it" do
    app = App.config(App.new(), %ServerConfig{port: "eighty"})

    assert_raise ArgumentError, ~r/port/, fn -> App.into_router(app) end
  end

  test "an unknown key of the server configuration raises before the server listens" do
    app = App.config(App.new(), %{compression: %{gzipp: true}})

    assert_raise ArgumentError, ~r/compression.*unknown field `gzipp`/, fn -> App.run(app) end
  end

  defp package_modules do
    {:ok, modules} = :application.get_key(:spikard, :modules)
    assert App in modules
    modules
  end

  # The name, the arity, the number of default arguments and the doc of each function definition.
  defp definitions(module) do
    {:docs_v1, _, :elixir, _, _, _, docs} = Code.fetch_docs(module)

    for {{:function, name, arity}, _, _, doc, metadata} <- docs, name != :__struct__ do
      {name, arity, Map.get(metadata, :defaults, 0), doc}
    end
  end

  defp public_functions(module) do
    module.__info__(:functions)
    |> Keyword.delete(:__struct__)
    |> Enum.sort()
  end
end
