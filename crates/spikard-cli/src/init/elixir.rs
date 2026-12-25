//! Elixir project scaffolder for Spikard applications.

use super::scaffolder::{ProjectScaffolder, ScaffoldedFile};
use crate::coordinates::{self, PACKAGE_VERSION};
use anyhow::Result;
use heck::{ToPascalCase, ToSnakeCase};
use std::path::{Path, PathBuf};

/// Elixir project scaffolder.
pub struct ElixirScaffolder;

impl ElixirScaffolder {
    fn app_name(project_name: &str) -> String {
        project_name.replace('-', "_").to_snake_case()
    }

    fn module_name(project_name: &str) -> String {
        Self::app_name(project_name).to_pascal_case()
    }

    fn generate_mix_exs(&self, project_name: &str) -> String {
        let app_name = Self::app_name(project_name);
        let module_name = Self::module_name(project_name);
        let spikard = coordinates::ELIXIR.package;

        format!(
            r#"defmodule {module_name}.MixProject do
  use Mix.Project

  def project do
    [
      app: :{app_name},
      version: "0.1.0",
      elixir: "~> 1.18",
      start_permanent: Mix.env() == :prod,
      deps: deps()
    ]
  end

  def application do
    [
      extra_applications: [:logger]
    ]
  end

  defp deps do
    [
      {{:{spikard}, "~> {PACKAGE_VERSION}"}},
      {{:jason, "~> 1.4"}}
    ]
  end
end
"#
        )
    }

    fn generate_formatter_exs(&self) -> String {
        r#"[
  inputs: ["{mix,.formatter}.exs", "{config,lib,test}/**/*.{ex,exs}"],
  line_length: 120
]
"#
        .to_string()
    }

    fn generate_app_module(&self, project_name: &str) -> String {
        let module_name = Self::module_name(project_name);

        format!(
            r#"defmodule {module_name} do
  @moduledoc "Generated Spikard application scaffold."

  alias {module_name}.Router
  alias Spikard.App

  @doc "The application. The server settings in `config` replace the defaults."
  @spec app(keyword()) :: App.t()
  def app(config \\ []) do
    defaults = %{{host: "127.0.0.1", port: 4000}}

    [config: Map.merge(defaults, Map.new(config))]
    |> App.new()
    |> Router.register()
  end

  @doc "Run the server until it stops."
  @spec run(keyword()) :: :ok | {{:error, term()}}
  def run(config \\ []), do: config |> app() |> App.run()
end
"#
        )
    }

    fn generate_router(&self, project_name: &str) -> String {
        let module_name = Self::module_name(project_name);

        format!(
            r#"defmodule {module_name}.Router do
  @moduledoc "The routes of the application and their handlers."

  alias Spikard.{{App, Request}}

  @spec register(App.t()) :: App.t()
  def register(app), do: App.get(app, "/health", &health/1)

  @spec health(Request.t()) :: App.response()
  def health(_request), do: %{{status_code: 200, content: %{{status: "ok"}}, headers: %{{}}}}
end
"#
        )
    }

    fn generate_test(&self, project_name: &str) -> String {
        let module_name = Self::module_name(project_name);

        format!(
            r#"defmodule {module_name}.RouterTest do
  use ExUnit.Case, async: true

  alias {module_name}.Router

  test "the server accepts the routes and the configuration" do
    assert Spikard.App.into_router({module_name}.app()) == :ok
  end

  test "the health handler reports a running service" do
    assert Router.health(%Spikard.Request{{}}).content == %{{status: "ok"}}
  end
end
"#
        )
    }

    fn generate_run_script(&self, project_name: &str) -> String {
        let module_name = Self::module_name(project_name);

        format!(
            r#"# The server accepts connections from this machine only, unless HOST names another address.
host = System.get_env("HOST", "127.0.0.1")
# `run/1` returns when the server stops, and another value than `:ok` when it cannot start.
:ok = {module_name}.run(host: host)
"#
        )
    }

    fn generate_gitignore(&self) -> String {
        r"/_build/
/deps/
/cover/
/.elixir_ls/
/.lexical/
erl_crash.dump
*.ez
.DS_Store
"
        .to_string()
    }
}

impl ProjectScaffolder for ElixirScaffolder {
    fn scaffold(&self, _project_dir: &Path, project_name: &str) -> Result<Vec<ScaffoldedFile>> {
        let app_name = Self::app_name(project_name);

        Ok(vec![
            ScaffoldedFile::new(PathBuf::from("mix.exs"), self.generate_mix_exs(project_name)),
            ScaffoldedFile::new(PathBuf::from(".formatter.exs"), self.generate_formatter_exs()),
            ScaffoldedFile::new(
                PathBuf::from(format!("lib/{app_name}.ex")),
                self.generate_app_module(project_name),
            ),
            ScaffoldedFile::new(
                PathBuf::from(format!("lib/{app_name}/router.ex")),
                self.generate_router(project_name),
            ),
            ScaffoldedFile::new(
                PathBuf::from(format!("test/{app_name}_test.exs")),
                self.generate_test(project_name),
            ),
            ScaffoldedFile::new(PathBuf::from("test/test_helper.exs"), "ExUnit.start()\n".to_string()),
            ScaffoldedFile::new(PathBuf::from("run.exs"), self.generate_run_script(project_name)),
            ScaffoldedFile::new(PathBuf::from(".gitignore"), self.generate_gitignore()),
        ])
    }

    fn next_steps(&self, project_name: &str) -> Vec<String> {
        vec![
            format!("cd {project_name}"),
            "mix deps.get".to_string(),
            "mix test".to_string(),
            "mix run run.exs".to_string(),
        ]
    }
}
