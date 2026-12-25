defmodule Spikard.AppTest do
  use ExUnit.Case, async: true

  alias Spikard.{App, Method, Request, RouteBuilder, ServerConfig}

  # Functions with `@doc false`: other modules of the package call them, applications do not.
  @internal %{App => [], Request => [from_native: 1]}

  @verbs [:get, :post, :put, :patch, :delete, :head, :options, :connect, :trace]

  for module <- [App, Request] do
    test "every public function of #{inspect(module)} has a spec and a doc" do
      functions = public_functions(unquote(module))
      {:ok, specs} = Code.Typespec.fetch_specs(unquote(module))

      refute functions == []
      assert functions -- Enum.map(specs, &elem(&1, 0)) == []
      assert documented_functions(unquote(module)) == functions -- @internal[unquote(module)]
    end
  end

  test "no exported function is a decorator" do
    {:ok, modules} = :application.get_key(:spikard, :modules)
    assert App in modules

    decorators =
      for module <- modules,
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

  test "a route builder registers a handler process" do
    app = App.route(App.new(), RouteBuilder.new(Method.get(), "/items"), self())

    assert [{"route", {_ref}, pid}] = app.registrations
    assert pid == self()
  end

  test "an invalid option raises an error that names it" do
    app = App.config(App.new(), %ServerConfig{port: "eighty"})

    assert_raise ErlangError, ~r/port/, fn -> App.into_router(app) end
  end

  defp documented_functions(module) do
    {:docs_v1, _, :elixir, _, _, _, docs} = Code.fetch_docs(module)

    docs
    |> Enum.flat_map(fn
      {{:function, name, arity}, _, _, doc, _} when is_map(doc) -> [{name, arity}]
      _entry -> []
    end)
    |> Enum.sort()
  end

  defp public_functions(module) do
    module.__info__(:functions)
    |> Keyword.delete(:__struct__)
    |> Enum.sort()
  end
end
