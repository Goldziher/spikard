defmodule Spikard.ServerConfigTest do
  use ExUnit.Case, async: true

  alias Spikard.App

  test "an unknown key in the server configuration raises before the server listens" do
    app = App.config(App.new(), %{max_body_siz: 1024})

    assert_raise ArgumentError, ~r/unknown field `max_body_siz`/, fn -> App.into_router(app) end
  end

  test "an unknown key in a nested setting raises" do
    app = App.config(App.new(), %{compression: %{gzipp: true}})

    assert_raise ArgumentError, ~r/unknown field `gzipp`/, fn -> App.into_router(app) end
  end
end
