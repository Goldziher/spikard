defmodule E2eElixir.MixProject do
  use Mix.Project

  def project do
    [
      app: :e2e_elixir,
      version: "0.1.0",
      elixir: "~> 1.17",
      deps: deps()
    ]
  end

  defp deps do
    [
      {:spikard, "0.17.0-rc.11"},
      {:rustler_precompiled, "~> 0.10"},
      {:rustler, "~> 0.38", runtime: false},
      {:finch, "~> 0.25"},
      {:req, "~> 0.7"},
      {:jason, "~> 1.4"}
    ]
  end
end
