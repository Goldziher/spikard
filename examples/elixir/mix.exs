defmodule SpikardExamples.MixProject do
  use Mix.Project

  def project do
    [
      app: :spikard_examples,
      version: "0.0.0",
      elixir: "~> 1.17",
      elixirc_paths: elixirc_paths(Mix.env()),
      deps: deps()
    ]
  end

  def application do
    [extra_applications: [:crypto, :inets, :logger]]
  end

  defp elixirc_paths(:test), do: ["test/support"]
  defp elixirc_paths(_env), do: []

  # rustler builds the native library, which is not published for an unreleased checkout.
  defp deps do
    [
      {:spikard, path: "../../packages/elixir"},
      {:rustler, "~> 0.38", runtime: false},
      {:rustler_precompiled, "~> 0.10"},
      {:jason, "~> 1.4"}
    ]
  end
end
