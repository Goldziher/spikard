"""Show that the App sections follow the package sources, and that each check fails when its source moves."""

import contextlib
import io
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path
from unittest import mock

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))
import app_surface  # noqa: E402
import docs_reference  # noqa: E402

LANGUAGES = {language.slug: language for language in app_surface.LANGUAGES}
# PHP and Elixir write their App in `alef generate`; the other eight are committed. ~keep
COMMITTED = {"python", "typescript", "ruby", "go", "java", "kotlin", "csharp", "c"}

PAGE = """---
title: "Python API Reference"
---

## Python API Reference <span class="version-badge">v0.18.0</span>

### Functions

#### schema_full()

### Types
"""
PYTHON = '''class App:
    """Application with typed handlers.

    Example::

        app = App()
    """

    def __init__(self) -> None:
        """Create an application."""

    def get(
        self, path: str, *, options: dict[str, str] | None = None
    ) -> Callable[[Handler], Handler]:
        """Register a ``GET`` route that costs $1."""
        return self._decorate(path)

    def post(self, path: str) -> None: ...
    def put(self, path: str) -> None: ...
    def patch(self, path: str) -> None: ...
    def delete(self, path: str) -> None: ...

    def run(self) -> None:
        """Run the server."""

    def _decorate(self, path: str) -> None: ...
'''
NAVIGATION = """nav = [
  { "Architecture Decisions" = [
    { "ADR Overview" = "adr-index.md" },
    { "ADR 0001 - Old title" = "adr/0001-first.md" },
  ] },
]
"""
ALEF = f"[workspace.sync]\nextra_paths = []\n\n{docs_reference.BEGIN}\n{docs_reference.END}\n\n[workspace.next]\n"
PYTHON_PAGE = "docs/reference/api-python.md"
APP = "packages/python/spikard/app.py"
SNIPPET = "docs/snippets/python/hello-world/app.md"


class Tree(unittest.TestCase):
    """A temporary repository."""

    def setUp(self) -> None:
        """Create the directory."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)

    def write(self, name: str, text: str) -> None:
        """Write a file of the tree."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def read(self, name: str) -> str:
        """Read a file of the tree."""
        return (self.root / name).read_text(encoding="utf-8")


class ReferenceTests(Tree):
    """Write the rules, apply them as alef does, then break one source per case."""

    def setUp(self) -> None:
        """Write a tree with one binding and bring it up to date."""
        super().setUp()
        patch = mock.patch.object(app_surface, "LANGUAGES", (LANGUAGES["python"],))
        patch.start()
        self.addCleanup(patch.stop)
        self.write(APP, PYTHON)
        self.write(PYTHON_PAGE, PAGE)
        self.write(SNIPPET, "```python\napp = App()\n```\n")
        self.write("alef.toml", ALEF)
        self.write("zensical.toml", NAVIGATION)
        self.write("docs/adr/0001-first.md", "---\nstatus: accepted\n---\n\n# First decision\n")

    def run_script(self, command: str) -> tuple[int, str]:
        """Run one command and return the exit status and the output."""
        output = io.StringIO()
        arguments = ["docs_reference.py", command, "--root", str(self.root)]
        with (
            mock.patch.object(sys, "argv", arguments),
            contextlib.redirect_stdout(output),
            contextlib.redirect_stderr(output),
        ):
            return docs_reference.main(), output.getvalue()

    def apply_rules(self) -> None:
        """Apply the rules to the pages like the regex crate: `$$` is a dollar sign and `${1}` a group."""
        for rule in tomllib.loads(self.read("alef.toml"))["workspace"]["sync"]["text_replacements"]:
            page = self.read(rule["path"])

            def expand(found: re.Match[str], replace: str = rule["replace"]) -> str:
                return re.sub(r"\$\$|\$\{(\d)\}", lambda part: found[int(part[1])] if part[1] else "$", replace)

            result, count = re.subn(rule["search"], expand, page)
            assert count == 1
            self.write(rule["path"], result)

    def refresh(self) -> None:
        """Render, and apply the rules."""
        status, output = self.run_script("render")
        assert status == 0, output
        self.apply_rules()

    def assert_problem(self, text: str, status: int = 1) -> None:
        """Assert that the check reports a problem."""
        found, output = self.run_script("check")
        assert text in output
        assert found == status

    def test_a_page_without_the_section_is_reported_once_per_function(self) -> None:
        """The generated reference of a binding has no App of its own."""
        _, output = self.run_script("check")
        names = re.findall(r"api-python\.md: no entry for (.*)", output)
        assert names == (["App()", "App.get()", "App.post()", "App.put()", "App.patch()", "App.delete()", "App.run()"])

    def test_the_rendered_tree_passes(self) -> None:
        """The section stands between the title and the functions, and holds the tested program."""
        self.refresh()
        assert self.run_script("check")[0] == 0
        page = self.read(PYTHON_PAGE)
        assert page.index("version-badge") < page.index("\n### App\n")
        assert page.index("\n### App\n") < page.index("\n### Functions\n")
        assert "```python\napp = App()\n```" in page
        assert "Register a `GET` route that costs $1." in page
        assert "_decorate" not in page
        assert "[workspace.next]" in self.read("alef.toml")

    def test_the_rules_can_be_applied_twice(self) -> None:
        """`alef sync-versions` applies them to a page that already holds the section."""
        self.refresh()
        before = self.read(PYTHON_PAGE)
        self.apply_rules()
        assert self.read(PYTHON_PAGE) == before

    def test_a_new_public_method_needs_an_entry(self) -> None:
        """A method that the page does not name fails the check."""
        self.refresh()
        self.write(APP, PYTHON + "    def stop(self) -> None: ...\n")
        self.assert_problem(f"{PYTHON_PAGE}: no entry for App.stop()")
        self.assert_problem("alef.toml: the App sections are out of date; run docs_reference.py render, then `mise run")

    def test_a_changed_signature_is_reported(self) -> None:
        """An entry with an old signature fails the check."""
        self.refresh()
        self.write(APP, PYTHON.replace("def run(self)", "def run(self, port: int)"))
        self.assert_problem(f"{PYTHON_PAGE}: the App section is out of date")

    def test_the_formatter_of_alef_may_drop_blank_lines(self) -> None:
        """`alef docs` leaves one blank line where a program has two."""
        self.write(SNIPPET, self.read(SNIPPET).replace("app = App()\n", "app = App()\n\n\nrun = app.run\n"))
        self.refresh()
        self.write(PYTHON_PAGE, self.read(PYTHON_PAGE).replace("app = App()\n\n\n", "app = App()\n\n"))
        assert self.run_script("check")[0] == 0

    def test_a_missing_program_is_reported(self) -> None:
        """A section without its program is not written."""
        (self.root / SNIPPET).unlink()
        self.assert_problem(f"{SNIPPET} does not exist", 2)
        assert self.run_script("render")[0] == 2

    def test_an_app_without_a_route_is_not_a_pass(self) -> None:
        """A scan that finds too little fails."""
        self.write(APP, "class App:\n    def run(self) -> None: ...\n")
        self.assert_problem("found no function for the methods get, post, put, patch, delete", 2)
        self.write(APP, PYTHON.replace("def run", "def _run"))
        self.assert_problem("found no function that starts the server", 2)

    def test_the_navigation_lists_every_decision_record(self) -> None:
        """A record that is new, gone or renamed fails the check, and render repairs the list."""
        self.assert_problem('zensical.toml: does not list { "ADR 0001 - First decision" = "adr/0001-first.md" },')
        self.refresh()
        self.write("docs/adr/0002-second.md", '# Use "one" log\n')
        self.assert_problem("adr/0002-second.md")
        self.refresh()
        assert self.run_script("check")[0] == 0
        entries = tomllib.loads(self.read("zensical.toml"))["nav"][0]["Architecture Decisions"]
        assert entries[-1] == {'ADR 0002 - Use "one" log': "adr/0002-second.md"}
        (self.root / "docs/adr/0002-second.md").unlink()
        self.assert_problem("lists no decision record with")

    def test_missing_markers_are_an_error(self) -> None:
        """The rules need their place in alef.toml."""
        self.write("alef.toml", "[workspace.sync]\n")
        assert self.run_script("render")[0] == 2


class SurfaceTree(Tree):
    """A small package of one language."""

    def surface(self, slug: str, files: dict[str, str]) -> tuple[dict[str, list[app_surface.Overload]], list[str]]:
        """Return the overloads of each function by name, and the names of the aliases."""
        for name, text in files.items():
            self.write(name, text)
        with mock.patch.object(app_surface, "check_complete"):
            types, aliases = app_surface.read(self.root, LANGUAGES[slug])
        entries = {entry.name: entry.overloads for kind in types for entry in kind.entries}
        return entries, [alias.name for alias in aliases]

    def failure(self, slug: str, files: dict[str, str]) -> str:
        """Return the error that reading a package raises."""
        try:
            self.surface(slug, files)
        except app_surface.SurfaceError as error:
            return str(error)
        return ""


class ScriptingSurfaceTests(SurfaceTree):
    """Read a small package of each scripting language."""

    def test_typescript(self) -> None:
        """Overloads share an entry."""
        text = """/** Handler. */
export type Handler<Body = unknown> = (
  request: Request<Body>,
) => Response;

export declare class App {
  constructor();
  /** Register a GET route. */
  get(path: string, handler: Handler): this;
  /** Register a GET route with options. */
  get<Body = unknown>(
    path: string,
    options: { body: Body },
  ): this;
  private hidden(): void;
}
"""
        entries, aliases = self.surface("typescript", {"crates/spikard-node/app.d.ts": text})
        assert list(entries) == ["App()", "App.get()"]
        assert entries["App.get()"][0].signature == "get(path: string, handler: Handler): this"
        assert entries["App.get()"][1].text == "Register a GET route with options."
        assert entries["App.get()"][1].signature.endswith("\n): this")
        assert aliases == ["Handler"]

    def test_typescript_describes_the_types_that_signatures_name(self) -> None:
        """The options of a route are followed to the types they extend, and other types are left out."""
        text = """/** Name. */
export type Method = "GET";

export type Handler = () => Response;

/** Settings. */
export interface Middleware {
  /** Not a Method. */
  bodyLimit?: number;
}

/** Options of a route. */
export interface RouteOptions<Body = unknown> extends Middleware {
  body?: Schema<Body>;
}

export declare class App {
  constructor();
  get(path: string, options: RouteOptions, handler: Handler): this;
}
"""
        name = "crates/spikard-node/app.d.ts"
        self.write(name, text)
        with mock.patch.object(app_surface, "check_complete"):
            _, aliases = app_surface.read(self.root, LANGUAGES["typescript"])
        assert [alias.name for alias in aliases] == ["Handler", "RouteOptions", "Middleware"]
        assert aliases[1].text == "Options of a route."
        assert aliases[1].signature.endswith("extends Middleware {\n  body?: Schema<Body>;\n}")
        renamed = text.replace("type Handler", "type Callback")
        assert "no declaration of Handler" in self.failure("typescript", {name: renamed})

    def test_ruby(self) -> None:
        """Private methods are left out."""
        text = """module Spikard
  class App
    # +config+ sets the options, see +#config+.
    def initialize(config = nil)
    end

    # Register a GET route.
    def get(path, middleware: nil, &block)
    end

    private

    def adapter(spec)
    end
  end
end
"""
        entries, _ = self.surface("ruby", {"packages/ruby/lib/spikard/app.rb": text})
        assert list(entries) == ["App.new()", "App.get()"]
        assert entries["App.new()"][0].text == "`config` sets the options, see `config`."
        assert entries["App.get()"][0].signature == "def get(path, middleware: nil, &block)"

    def test_php(self) -> None:
        """A parameter has a type, and indented code becomes a block."""
        text = """<?php
final class App
{
    public function __construct() {}

    /**
     * Set the configuration.
     *
     * Usage:
     *   $app->config($config);
     *
     * @param class-string|null $config  The options.
     * @throws \\Exception  When one is invalid.
     */
    public function config(
        ServerConfig $config,
    ): self
    {
    }

    private function hidden(): void {}
}
"""
        entries, _ = self.surface("php", {"packages/php/src/App.php": text})
        assert list(entries) == ["App()", "App.config()"]
        config = entries["App.config()"][0]
        assert "```php\n$app->config($config);\n```" in config.text
        assert "- `$config` (`class-string|null`): The options." in config.text
        assert "**Throws:** `\\Exception` When one is invalid." in config.text
        assert config.signature == "public function config(\n    ServerConfig $config,\n): self"

    def test_elixir(self) -> None:
        """A function shows its specification, and a public one without a specification is an error."""
        text = '''defmodule Spikard.App do
  @moduledoc """
  Builds an application.

      App.new()
      |> App.run()

  Options come last.
  """

  @type t :: %__MODULE__{config: config()}
  @type config :: map() | nil
  @type unused :: atom()
  @type response :: map()

  @typedoc "An option."
  @type option ::
          {:body, map()}
          | {:middleware, [middleware_option()]}

  @type middleware_option :: {:cors, map()}

  @typedoc "Answers a request."
  @type handler :: (Request.t() -> map())

  @doc """
  Register a handler.
  """
  @spec get(t(), String.t(), handler(), [option()]) :: t()
  def get(app, path, handler, opts), do: route(app, path, handler)

  defp route(app, _path, _handler), do: app
end
'''
        name = "packages/elixir/lib/spikard/app.ex"
        entries, aliases = self.surface("elixir", {name: text})
        overload = app_surface.Overload(
            "@spec get(t(), String.t(), handler(), [option()]) :: t()", "Register a handler."
        )
        assert entries == {"Spikard.App.get()": [overload]}
        assert aliases == ["handler", "response", "config", "option", "middleware_option"]
        with mock.patch.object(app_surface, "check_complete"):
            types, _ = app_surface.read(self.root, LANGUAGES["elixir"])
        example = "```elixir\nApp.new()\n|> App.run()\n```"
        assert types[0].text == f"Builds an application.\n\n{example}\n\nOptions come last."
        assert "no declaration of response" in self.failure(
            "elixir", {name: text.replace("@type response", "@typep r")}
        )
        assert "no @spec for stop" in self.failure(
            "elixir", {name: text.replace("  defp", "  def stop(app), do: app\n\n  defp")}
        )


class CompiledSurfaceTests(SurfaceTree):
    """Read a small package of each compiled language."""

    def test_go(self) -> None:
        """Methods come from every file of the package except its tests, and an option lists what makes one."""
        files = {
            "packages/go/typed.go": "type TypedHandler func(dto any) error\n\ntype TypedApp struct {\n\tinner *App\n}\n\n"
            "// Get registers a route.\nfunc (a *TypedApp) Get(path string, opts ...RouteOption) error {\n}\n\n"
            "// RouteOption changes a route.\ntype RouteOption func(*RouteBuilder) error\n\n"
            "// WithLimit sets a limit.\nfunc WithLimit(bytes uint) RouteOption {\n}\n",
            "packages/go/app.go": "// App wraps an *Owner.\ntype App struct {\n\towner int\n}\n\n"
            "// NewApp creates an App.\nfunc NewApp() (*App, error) {\n}\n\nfunc (s *App) hidden() {\n}\n",
            "packages/go/run.go": "// Run serves [App] requests.\nfunc (s *App) Run(ctx context.Context) error {\n}\n",
            "packages/go/app_test.go": "func (s *App) OnlyInTests() {\n}\n",
        }
        entries, aliases = self.surface("go", files)
        assert list(entries) == ["TypedApp.Get()", "NewApp()", "App.Run()"]
        assert aliases == ["TypedHandler", "RouteOption"]
        with mock.patch.object(app_surface, "check_complete"):
            _, found = app_surface.read(self.root, LANGUAGES["go"])
        assert found[1].signature == (
            "type RouteOption func(*RouteBuilder) error\n\n"
            "// WithLimit sets a limit.\nfunc WithLimit(bytes uint) RouteOption"
        )
        self.write("packages/go/run.go", files["packages/go/run.go"] + "\nfunc (s *App) Start() *Server {\n}\n")
        assert "no declaration of Server" in self.failure("go", {})
        assert entries["App.Run()"][0].text == "Run serves `App` requests."
        assert entries["App.Run()"][0].signature == "func (s *App) Run(ctx context.Context) error"

    def test_java(self) -> None:
        """Annotations stand between the comment and the method, and nested types are left out."""
        text = """public class App implements AutoCloseable {
    public static final Clock CLOCK = Clock.of(1);

    /**
     * Registers a route for {@code /users/{id}}, see {@link #run()}.
     *
     * @param path the path
     * @return this app
     */
    @Override
    public synchronized App get(final String path) {
        return this;
    }

    private static final class Entry {
        public void close() {
        }
    }
}
"""
        java = "packages/java/src/main/java/dev/spikard"
        callable_type = "public interface Callable {\n    String call(String request);\n}\n"
        entries, aliases = self.surface("java", {f"{java}/App.java": text, f"{java}/Callable.java": callable_type})
        assert aliases == ["Callable"]
        assert list(entries) == ["App.get()"]
        method = entries["App.get()"][0]
        assert method.signature == "public App get(final String path)"
        assert "Registers a route for `/users/{id}`, see `run()`." in method.text
        assert "- `path`: the path" in method.text
        assert "**Returns:** this app" in method.text

    def test_kotlin(self) -> None:
        """Both a class and extension functions count, and the code of a comment stays as it is."""
        files = {
            "packages/kotlin/src/main/kotlin/App.kt": "/**\n * Adds routes.\n *\n * ```kotlin\n * app.routes {\n"
            " *     get<Int>()\n * }\n * ```\n */\npublic fun App.routes(\n    block: Routes.() -> Unit,\n"
            "): App = apply {}\n",
            "packages/kotlin/src/main/kotlin/Routes.kt": "public typealias RouteHandler = () -> Unit\n\n"
            "public typealias RouteOptions = () -> Unit\n\npublic class Routes internal constructor() {\n"
            "    public fun get(options: Options = { this }): Unit =\n        route()\n\n"
            "    private fun hidden() {\n    }\n}\n",
            "packages/java/src/main/java/dev/spikard/Callable.java": "public interface Callable {\n    void call();\n}\n",
            "packages/java/src/main/java/dev/spikard/App.java": "public class App {\n    public App() {\n    }\n\n"
            "    public App config(final ServerConfig config) {\n    }\n\n    public int get(final String path) {\n"
            "    }\n\n    public void start() {\n    }\n}\n",
        }
        entries, aliases = self.surface("kotlin", files)
        assert aliases == ["RouteHandler", "RouteOptions"]
        assert list(entries) == ["App.routes()", "Routes.get()"]
        assert "```kotlin\napp.routes {\n    get<Int>()\n}\n```" in entries["App.routes()"][0].text
        assert entries["Routes.get()"][0].signature == "public fun get(options: Options = { this }): Unit"
        with mock.patch.object(app_surface, "check_complete"):
            types, _ = app_surface.read(self.root, LANGUAGES["kotlin"])
        assert types[0].text.startswith("`App` is the Java class `dev.spikard.App`")
        assert "(api-java.md#app) describes `App()`, `App.config()` and `App.start()`." in types[0].text
        (self.root / "packages/java/src/main/java/dev/spikard/App.java").unlink()
        assert "no declaration of App" in self.failure("kotlin", {})

    def test_csharp(self) -> None:
        """XML comments become Markdown, and a type declared twice is an error."""
        text = """public sealed class App : IAsyncDisposable
{
    public IPEndPoint? EndPoint { get; private set; }

    /// <summary>Handles <paramref name="path"/> with <see cref="Response"/>.</summary>
    /// <exception cref="AppException">The route is bad.</exception>
    public unsafe App Get(string path, Func<Request, Task<Response>> handler)
    {
    }

    /// <inheritdoc cref="Get(string)"/>
    public App Get(string path) => this;
}
"""
        entries, _ = self.surface("csharp", {"packages/csharp/src/Spikard/App.cs": text})
        assert list(entries) == ["App.Get()"]
        first, second = entries["App.Get()"]
        assert first.text == "Handles `path` with `Response`.\n\n**Throws:** `AppException` The route is bad."
        assert first.signature == "public App Get(string path, Func<Request, Task<Response>> handler)"
        assert second == app_surface.Overload("public App Get(string path)", "")
        assert "App is declared in" in self.failure("csharp", {"packages/csharp/src/Spikard/Copy.cs": text})

    def test_c(self) -> None:
        """Only the functions of an application and a server count."""
        text = """/**
 * Register a route.
 *
 * # Safety
 * - `owner` must be valid <always>.
 * Returns 0 on success.
 */
int32_t spikard_app_get(Handle owner,
                        char *(*callback)(void*));

Handle spikard_server_config_default(void);
int32_t spikard_server_stop(Handle server);
"""
        entries, _ = self.surface("c", {"crates/spikard-ffi/include/spikard.h": text})
        assert list(entries) == ["spikard_app_get()", "spikard_server_stop()"]
        assert "**Safety:**\n\n- `owner` must be valid &lt;always>.\n\n" in entries["spikard_app_get()"][0].text


class RepositoryTests(unittest.TestCase):
    """Read the packages of this repository."""

    def test_every_package_with_a_committed_app_can_be_read(self) -> None:
        """A generator that changes the form of an App fails here and not in the documentation."""
        present = {slug for slug, language in LANGUAGES.items() if any(ROOT.glob(language.files))}
        assert present >= COMMITTED
        for slug in sorted(present):
            with self.subTest(slug):
                types, _ = app_surface.read(ROOT, LANGUAGES[slug])
                assert types

    def test_every_tier_1_and_tier_2_binding_has_a_section(self) -> None:
        """ADR 0026 lists ten of them."""
        tiers = {"python", "typescript", "ruby", "php", "elixir", "go", "java", "kotlin", "csharp", "c"}
        assert set(LANGUAGES) == tiers
        for language in LANGUAGES.values():
            assert (ROOT / docs_reference.page_of(language)).is_file(), language.slug


if __name__ == "__main__":
    unittest.main()
