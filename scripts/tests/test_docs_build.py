"""Show that the docs build passes on sourced pages and fails on each block, version or value that has no source."""

import json
import os
import re
import subprocess
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/docs_build.py"
SNIPPET_CHECK = ROOT / "scripts/ci/python/docs_snippet_check.py"
APP = "examples/python/hello/app.py"
SNIPPET = "docs/snippets/python/hello/hello_route.md"
GUIDE = "docs/guides/routing.md"
INSTALL = "docs/getting-started/installation.md"
UNSOURCED = "scripts/ci/python/docs_unsourced_blocks.txt"
FACTS = "templates/readme/partials/facts.md.jinja"
NOTHING_CHECKED = 2

MANIFESTS = {
    "packages/python/pyproject.toml": 'requires-python = ">=3.11"\n',
    "crates/spikard-node/package.json": '{"engines": {"node": ">= 22"}}\n',
    "packages/ruby/spikard.gemspec": '  spec.required_ruby_version = ">= 3.3.0"\n',
    "packages/php/composer.json": '{"require": {"php": ">=8.3"}}\n',
    "packages/elixir/mix.exs": '      elixir: "~> 1.17",\n',
    "packages/go/go.mod": "module example.com/go\n\ngo 1.27\n",
    "packages/java/pom.xml": "<maven.compiler.release>25</maven.compiler.release>\n",
    "packages/csharp/Spikard/Spikard.csproj": "<TargetFramework>net10.0</TargetFramework>\n",
    "packages/kotlin/build.gradle.kts": 'kotlin("jvm") version "2.4.10"\njvmTarget.set(JvmTarget.JVM_21)\n',
    "packages/dart/pubspec.yaml": 'environment:\n  sdk: ">=3.13.0 <4.0.0"\n',
    "Package.swift": "// swift-tools-version: 6.2\n.macOS(.v26),\n.iOS(.v16),\n",
    "scripts/ci/release/tier_versions.py": 'TAG_VERSIONED = ("ffi", "php")\n',
    "packages/zig/build.zig.zon": '.minimum_zig_version = "0.17.0",\n',
}
REGISTRIES = {
    "pypi": ["spikard"],
    "npm": ["@spikard/node"],
    "npm-wasm": ["@spikard/node-wasm"],
    "rubygems": ["spikard"],
    "packagist": ["goldziher/spikard"],
    "crates": ["spikard", "spikard-cli", "spikard-ffi"],
    "hex": ["spikard"],
    "go": ["example.com/go"],
    "maven-java": ["dev.spikard:spikard"],
    "maven-kotlin": ["dev.spikard:spikard-kotlin"],
    "maven-android": ["dev.spikard:spikard-android"],
    "nuget": ["Spikard"],
    "pub": ["spikard"],
}
KINDS = {"npm-wasm": "npm", "maven-java": "maven", "maven-kotlin": "maven", "maven-android": "maven"}
PLATFORMS = """
[targets.linux]
label = "Linux"
support = "required"
primary = true

[targets.musl]
label = "Linux (musl)"
support = "required"
primary = false

[bindings.python]
runtimes = ["3.11", "3.12"]

[bindings.c-ffi]
runtimes = []

[languages.python]
runtime = "Python"
natives = "python"
registry = "pypi"
codegen = "guaranteed"

[languages.typescript]
runtime = "Node"
platforms = ["any"]
registry = "npm"
codegen = "guaranteed"

[languages.ffi]
runtime = "none"
natives = "c-ffi"
registry = "crates"
codegen = "none"

[languages.elixir]
otp = "25"

""" + "\n".join(
    f"[registries.{name}]\nkind = {json.dumps(KINDS.get(name, name))}\npackages = {json.dumps(packages)}\n"
    for name, packages in REGISTRIES.items()
)
SUPPORT_PAGE = "docs/reference/support-matrix.md"
REFERENCE = "#### RouteBuilder\n\n###### cors()\n\n#### ServerConfig\n\n| `port?` | `int` |\n"
SUPPORT = {
    "scripts/ci/python/docs_support_matrix.toml": """
[[features]]
name = "Routing"
tiers = [1, 2]
exports = ["App.get|App.route", "App.post"]
categories = ["http_methods"]

[[features]]
name = "CORS"
tiers = [1]
exports = ["RouteBuilder.cors", "ServerConfig.port"]
categories = ["cors"]

[[features]]
name = "Hooks"
tiers = []
exports = ["App.on_request"]
categories = ["hooks"]

[bindings.python]
page = "api-python.md"
app = ["packages/python/spikard/old_app.py|packages/python/spikard/app.py"]
suite = "python"

[bindings.typescript]
page = "api-typescript.md"
app = ["crates/spikard-node/app.d.ts"]
suite = "node"

[bindings.ffi]
page = "api-c.md"
app = ["crates/spikard-ffi/include/spikard.h"]
""",
    "docs/reference/api-python.md": f'---\ntitle: "Python API Reference"\n---\n\n{REFERENCE}',
    "docs/reference/api-typescript.md": REFERENCE,
    "docs/reference/api-c.md": "#### SPIKARDRouteBuilder\n\n###### spikard_route_builder_cors()\n",
    "packages/python/spikard/app.py": "class App:\n    def get(self): ...\n\n    def post(self): ...\n",
    "crates/spikard-node/app.d.ts": "export class App {\n  get<T>(path: string): void;\n  post(path: string): void;\n}\n",
    "crates/spikard-ffi/include/spikard.h": "int32_t spikard_app_get(Handle owner);\nvoid spikard_free(void);\n",
    "crates/spikard/src/lib.rs": "impl App { pub fn on_request(&mut self) {} }\n",
    "crates/spikard-wasm/package.json": '{"engines": {"node": ">= 22"}}\n',
    "crates/spikard-e2e-http/binding-gaps.json": json.dumps(
        {
            "contract_suites": {"node": "Runs against the mock server."},
            "gaps": [
                {"capability": "hooks", "categories": ["hooks"], "bindings": ["python"], "reason": "No API | yet."}
            ],
        }
    ),
    "fixtures/skips.toml": '[[skip]]\nfixtures = ["cors_null"]\nlanguages = ["python"]\nhow = "omitted"\nreason = "Not possible."\n\n'
    '[[skip]]\ncategory = "hooks"\nlanguages = ["python"]\nhow = "skipped"\nreason = "No API."\n',
    "fixtures/http_methods.json": '[{"id": "01_get_works"}, {"id": "02_post_works"}]',
    "fixtures/cors.json": '[{"id": "cors_max_age", "category": "cors"}, {"id": "cors_null", "category": "cors"}]',
    "fixtures/hooks.json": '[{"id": "hook_runs", "category": "hooks"}]',
    "fixtures/schema.json": "{}",
    SUPPORT_PAGE: "# Support matrix\n\n{{ support.source }}\n\n{{ support.bindings }}\n\n{{ support.exports.1 }}\n\n"
    "{{ support.exports.2 }}\n\n{{ support.tests.1 }}\n\n{{ support.tests.2 }}\n\n{{ support.gaps }}\n\n"
    "{{ support.mutation }}\n\n"
    "{{ support.skips }}\n",
}
# The complete programs, one for each Tier 1 language, and the navigation that llms.txt is written from. ~keep
PROGRAMS = {
    "examples/python/hello-world/app.py": '"""A route."""\n\n# region: app\napp = App()\napp.run()\n# endregion\n',
    "examples/typescript/hello-world/app.ts": "// region: app\nconst app = new App();\nawait app.run();\n// endregion\n",
}
# The agent skill shows a program for each topic and language, and every region needs a page. ~keep
SKILL = "plugin/.ai-rulez/skills/spikard/references"
SKILL_LANGUAGES = {"python": ("py", "#"), "typescript": ("ts", "//"), "ruby": ("rb", "#"), "rust": ("rs", "//")}
SKILL_REGIONS = [
    f"{language}/{topic}/app"
    for language in SKILL_LANGUAGES
    for topic in ("hello-world", "validation", "auth", "error-handling", "testing")
]
ZENSICAL = """
[project]
site_name = "Test"
site_description = "A toolkit"
site_url = "https://example.com/test"
nav = [
  { "Home" = "index.md" },
  { "Getting Started" = [{ "Installation" = "getting-started/installation.md" }] },
  { "Guides" = [{ "Auth" = "guides/auth.md" }] },
  { "Reference" = [{ "Support" = "reference/support-matrix.md" }, { "Python" = "reference/api-python.md" }] },
]
"""
SITE_PAGES = {
    "docs/index.md": "# Home\n\nStart here.\n",
    "docs/guides/auth.md": "# Auth\n\nCheck a key. See [install](../getting-started/installation.md#python).\n\n"
    '=== "Python"\n\n    --8<-- "snippets/python/hello-world/app.md"\n\n=== "TypeScript"\n\n'
    '    --8<-- "snippets/typescript/hello-world/app.md"\n',
}
# One type from the registry, and one that another crate writes as text. ~keep
PROBLEMS = {
    "crates/spikard-core/src/problem_code.rs": 'pub const PROBLEM_BASE_URI: &str = "https://example.com/test/errors/";\n'
    'problem_codes! {\n    NotFound {\n        code: "not_found",\n        slug: "not-found",\n    },\n}\n',
    "crates/spikard-graphql/src/error.rs": 'const TYPE: &str = "https://example.com/test/errors/json-error";\n',
    "docs/errors/not-found.md": "# Not found\n",
    "docs/errors/json-error.md": "# JSON error\n",
}
STUB = """#!{python}
import pathlib, sys
docs = pathlib.Path("docs")
for page in docs.rglob("*.md"):
    site = pathlib.Path("site") / page.relative_to(docs).with_suffix("")
    site = site.parent if site.name == "index" else site
    site.mkdir(parents=True, exist_ok=True)
    (site / "index.html").write_text(page.read_text())
print("stub", *sys.argv[1:])
"""


def marked(region: str, code: str = "stale") -> str:
    """A block of the skill with the marker of its region."""
    return f"<!-- example: {region} -->\n\n```{region.partition('/')[0]}\n{code}\n```\n"


def cargo(version: str) -> str:
    """The workspace manifest with one version."""
    return f'[workspace.package]\nversion = "{version}"\nrust-version = "1.99"\n'


class DocsTree(unittest.TestCase):
    """A small tree that passes every check."""

    def setUp(self) -> None:
        """Write an example, the pages that use it, and the files that hold the facts."""
        directory = tempfile.TemporaryDirectory(prefix="docs-build-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("Cargo.toml", cargo("0.18.0"))
        self.write("CHANGELOG.md", "# Changelog\n\n## [0.18.0]\n\n## [0.17.2]\n")
        self.write("platforms.toml", PLATFORMS)
        self.write("zensical.toml", ZENSICAL)
        for name, text in (MANIFESTS | SUPPORT | PROGRAMS | SITE_PAGES | PROBLEMS).items():
            self.write(name, text)
        self.write(
            "alef.toml",
            '[[crates]]\n[crates.readme.languages.python]\ntier = 1\ntemplate = "python.md"\npackage_name = "spikard"\n'
            'snippets = { hello_route = "hello/hello_route.md", quickstart = "hello-world/app.md" }\n'
            '[crates.readme.languages.typescript]\ntier = 1\npackage_name = "@spikard/node"\n'
            'snippets = { quickstart = "hello-world/app.md" }\n'
            '[crates.readme.languages.ffi]\ntier = 2\npackage_name = "spikard-ffi"\n',
        )
        self.write("templates/readme/partials/badges.html.jinja", "<badge>\n")
        self.write(
            "templates/readme/partials/tier.md.jinja",
            "{% if tier == 1 %}\n>\n> **Binding tier 1.**\n"
            "{% elif tier == 2 %}\n>\n> **Binding tier 2: preview.**\n{% endif %}\n",
        )
        self.write(
            "templates/readme/root.md",
            "{% include 'partials/badges.html.jinja' %}\n`{{ package.go }}`\n\n"
            "{{ 'hello/hello_route.md' | include_snippet('python') }}\n",
        )
        self.write(
            APP,
            '"""Module."""\n\n\ndef main():\n    # region: hello_route\n    app = App()\n\n    app.run()\n'
            "    # endregion\n    return app\n",
        )
        self.write(GUIDE, '=== "Python"\n\n    --8<-- "snippets/python/hello/hello_route.md"\n\n```bash\nls\n```\n')
        self.write(
            INSTALL,
            'Requires Python {{ minimum.python }}.\n\n```toml\nspikard = "{{ version }}"\n```\n\n{{ tier.1 }}\n',
        )
        self.write_skill()
        assert self.run_docs("render")[0] == 0
        for language in ("python", "typescript"):
            program = self.read(f"docs/snippets/{language}/hello-world/app.md")
            self.write(f"packages/{language}/README.md", f"# Package\n\n{program}")

    def write_skill(self) -> None:
        """Write the programs of the agent skill, a page that shows them, and a skill whose blocks are stale."""
        for region in SKILL_REGIONS:
            language = region.split("/")[0]
            suffix, comment = SKILL_LANGUAGES[language]
            program = f"examples/{region}.{suffix}"
            if program not in PROGRAMS:
                self.write(program, f"{comment} region: app\n{region}\n{comment} endregion\n")
        self.write("docs/guides/examples.md", "\n".join(f'--8<-- "snippets/{region}.md"\n' for region in SKILL_REGIONS))
        for language in SKILL_LANGUAGES:
            blocks = [marked(region) for region in SKILL_REGIONS if region.startswith(f"{language}/")]
            self.write(f"{SKILL}/{language}.md", "\n".join([f"# {language}\n", *blocks, "The end.\n"]))

    def write(self, name: str, text: str) -> None:
        """Write one file of the tree."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def read(self, name: str) -> str:
        """Read one file of the tree."""
        return (self.root / name).read_text(encoding="utf-8")

    def replace(self, name: str, old: str, new: str) -> None:
        """Change text that must be in the file."""
        text = self.read(name)
        assert old in text, f"{name} has no {old!r}"
        self.write(name, text.replace(old, new))

    def append(self, name: str, text: str) -> None:
        """Append to one file of the tree."""
        self.write(name, self.read(name) + text)

    def run_docs(self, command: str, *options: str, path: str = "") -> tuple[int, str]:
        """Run one command over the tree."""
        environment = {**os.environ, "PATH": f"{path}{os.pathsep}{os.environ['PATH']}"}
        result = subprocess.run(  # noqa: S603
            [sys.executable, str(SCRIPT), command, "--root", str(self.root), *options],
            capture_output=True,
            text=True,
            check=False,
            env=environment,
        )
        return result.returncode, result.stdout + result.stderr

    def stub_zensical(self) -> str:
        """Install a `zensical` that writes one HTML file for each page, and return its directory."""
        self.write("tools/zensical", STUB.format(python=sys.executable))
        (self.root / "tools/zensical").chmod(0o755)
        return str(self.root / "tools")

    def assert_reported(self, message: str) -> None:
        """The check fails and names the problem, and nothing else."""
        status, output = self.run_docs("check")
        assert status == 1, output
        assert message in output, output
        assert "\n1 problems\n" in output, output


class SkillTests(DocsTree):
    """Give the agent skill a program that is not a region."""

    PAGE = f"{SKILL}/python.md"

    def assert_blocked(self, message: str) -> None:
        """The check reports the problem, and `render` refuses it and leaves the page as it is."""
        self.assert_reported(message)
        before = self.read(self.PAGE)
        status, output = self.run_docs("render")
        assert status == 1, output
        assert message in output, output
        assert self.read(self.PAGE) == before

    def test_render_fills_the_programs(self) -> None:
        """`render` replaced every stale block and nothing else."""
        page = self.read(self.PAGE)
        assert "```python\npython/validation/app\n```\n" in page
        assert "stale" not in page
        assert page.startswith("# python\n")
        assert page.endswith("The end.\n")
        assert "skill    20 programs in 4 pages" in self.run_docs("check")[1]

    def test_edited_program_fails_until_rendered(self) -> None:
        """A program typed over the region is reported."""
        self.replace(self.PAGE, "python/auth/app\n```", "typed()\n```")
        self.assert_reported(f"{self.PAGE}: differs from examples/; run `mise run docs:render`")
        assert self.run_docs("render")[0] == 0
        assert self.run_docs("check")[0] == 0

    def test_program_without_a_marker_fails(self) -> None:
        """No CI job runs a typed program."""
        self.append(self.PAGE, "\n```python\ntyped()\n```\n")
        self.assert_blocked("python block without an example marker")

    def test_program_whose_region_does_not_exist_fails(self) -> None:
        """A wrong name is reported and does not empty the block."""
        self.append(self.PAGE, "\n" + marked("python/hello-world/other"))
        self.assert_blocked("examples/ has no region python/hello-world/other")

    def test_marker_without_a_block_fails(self) -> None:
        """A marker at the end of the page, or above other text, fills nothing."""
        text = self.read(self.PAGE)
        for end in ("", "\nText.\n"):
            self.write(self.PAGE, f"{text}\n<!-- example: python/auth/app -->\n{end}")
            self.assert_blocked("the marker needs an empty line and a code block below it")

    def test_misspelled_marker_fails(self) -> None:
        """An unknown marker would leave its block without a check."""
        self.append(self.PAGE, "\n<!-- example python/auth/app -->\n")
        self.assert_blocked("not a valid example marker")

    def test_missing_topic_fails(self) -> None:
        """Every language shows a route, validation, authentication, errors and tests."""
        self.replace(self.PAGE, marked("python/testing/app", "python/testing/app"), "")
        self.assert_blocked("no example python/testing")

    def test_missing_skill_fails(self) -> None:
        """Finding no page is not a pass."""
        for language in SKILL_LANGUAGES:
            (self.root / SKILL / f"{language}.md").unlink()
        status, output = self.run_docs("check")
        assert status == 1, output
        assert output.count("skills/spikard: no example ") == len(SKILL_REGIONS), output


class PluginClientTests(unittest.TestCase):
    """Compare what the README and the plugin guide say about the coding agents that can install the plugin."""

    def clients(self, page: str) -> tuple[list[str], list[str]]:
        """The agents with an install command and those without one, which each page lists in one line."""
        text = (ROOT / page).read_text(encoding="utf-8")
        found = []
        for start in ("Install it in ", "Only manifests, without an install command: "):
            lines = [line.partition(start)[2] for line in text.splitlines() if start in line]
            assert len(lines) == 1, f"{page}: {len(lines)} lines with {start!r}"
            names = lines[0].partition(". ")[0].rstrip(".").replace(" and ", ", ")
            found.append(names.split(", "))
        return found[0], found[1]

    def test_every_page_names_the_same_clients(self) -> None:
        """The template, the README and the guide agree, and the guide has a section for each agent."""
        guide = "docs/guides/agent-plugins.md"
        installable, others = self.clients(guide)
        assert self.clients("templates/readme/root.md") == (installable, others)
        assert self.clients("README.md") == (installable, others)
        text = (ROOT / guide).read_text(encoding="utf-8")
        assert re.findall(r"^### (.+)$", text, re.MULTILINE) == installable
        assert not set(installable) & set(others)
        assert len(installable) + len(others) == len(self.runtimes()), "a runtime of the plugin is missing"

    def runtimes(self) -> list[str]:
        """The clients that ai-rulez generates the plugin for."""
        config = (ROOT / "plugin/.ai-rulez/config.plugins.toml").read_text(encoding="utf-8")
        return tomllib.loads(config)["plugin"]["runtimes"]


class DocsBuildTests(DocsTree):
    """Break one source of the tree per case."""

    def test_sourced_tree_passes_and_prints_its_counts(self) -> None:
        """The check passes, and says how much it looked at."""
        status, output = self.run_docs("check")
        assert status == 0, output
        assert "regions  21 extracted from 21 example files" in output
        assert "pages    32 checked" in output
        assert "21 from a region, 2 shell, configuration or output" in output

    def test_region_is_extracted_without_its_indentation(self) -> None:
        """The snippet and the README hold the code of the region, without the markers."""
        code = "```python\napp = App()\n\napp.run()\n```\n"
        assert self.read(SNIPPET) == code
        assert self.read("README.md") == f"<badge>\n`example.com/go`\n\n{code}"

    def test_php_region_gets_the_opening_tag(self) -> None:
        """A snippet saved as a file runs as PHP, also when the tag stands above the marker."""
        sys.path.insert(0, str(SCRIPT.parent))
        import docs_regions  # noqa: PLC0415

        above = "<?php\n// region: app\nrun();\n// endregion\n"
        inside = "// region: app\n<?php\n\nrun();\n// endregion\n"
        for text in (above, inside):
            regions, problems = docs_regions.parse_regions("app.php", "php/hello", "php", text)
            assert not problems
            assert [region.code for region in regions] == ["<?php\n\nrun();\n"]

    def test_hand_typed_block_fails(self) -> None:
        """A block typed into a guide is reported, also in a quote, a list or a tab."""
        for opening, prefix in (("```python", ""), ("~~~ py", ""), ("> ```python", "> "), ("- ```rust", "  ")):
            with self.subTest(opening=opening):
                before = self.read(GUIDE)
                self.append(GUIDE, f"\n{opening}\n{prefix}app.get()\n{prefix}{opening.lstrip('>- ')[:3]}\n")
                self.assert_reported(f"{GUIDE}:9: ")
                self.write(GUIDE, before)

    def test_block_without_a_language_fails(self) -> None:
        """Leaving the language out does not hide a block."""
        self.append(GUIDE, "\n```\napp.get()\n```\n")
        self.assert_reported("block without a language is not a region")

    def test_block_in_a_readme_template_fails(self) -> None:
        """The templates of the package READMEs follow the same rule."""
        self.write("templates/readme/python.md", "```python\napp.get()\n```\n")
        self.assert_reported("templates/readme/python.md:1: python block is not a region")

    def test_manifest_fragment_needs_its_title(self) -> None:
        """A dependency line in a program language passes when its title names the manifest."""
        self.append(GUIDE, '\n```elixir title="mix.exs"\n{:spikard, "~> {{ version_minor }}"}\n```\n')
        assert self.run_docs("check")[0] == 0
        self.replace(GUIDE, "mix.exs", "app.exs")
        self.assert_reported("elixir block is not a region")
        self.replace(GUIDE, '```elixir title="app.exs"', '```python title="mix.exs"')
        self.assert_reported("python block is not a region")

    def test_unreferenced_region_fails(self) -> None:
        """A region that no page includes is reported before and after it is extracted."""
        self.append(APP, "\n# region: unused\nprint()\n# endregion\n")
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "region unused has no docs/snippets/python/hello/unused.md" in output
        assert self.run_docs("render")[0] == 0
        self.assert_reported("docs/snippets/python/hello/unused.md: no page includes this snippet")

    def test_changed_region_fails_until_rendered(self) -> None:
        """A snippet that differs from its region is reported, and `render` corrects it."""
        self.replace(APP, "app.run()", "app.run(port=1)")
        self.assert_reported(f"{SNIPPET}: differs from {APP}")
        assert self.run_docs("render")[0] == 0
        assert self.run_docs("check")[0] == 0
        assert "port=1" in self.read("README.md")

    def test_include_that_does_not_resolve_fails(self) -> None:
        """A page and a template can name only a region that exists."""
        self.append(GUIDE, '\n--8<-- "snippets/python/missing.md"\n')
        self.assert_reported(f"{GUIDE}: includes missing snippets/python/missing.md")

    def test_removed_region_leaves_a_hand_written_snippet(self) -> None:
        """A snippet without its region is a hand-written block."""
        self.write("examples/python/hello/other.py", "# region: other\nprint()\n# endregion\n")
        self.append(GUIDE, '\n--8<-- "snippets/python/hello/other.md"\n')
        assert self.run_docs("render")[0] == 0
        assert self.run_docs("check")[0] == 0
        self.write("examples/python/hello/other.py", "print()\n")
        self.assert_reported("docs/snippets/python/hello/other.md:1: python block is not a region")

    def test_wrong_markers_fail(self) -> None:
        """A marker with a mistake is an error, not a comment."""
        cases = {
            "# region other\nx = 1\n# endregion\n": "not a valid region marker",
            "# region: Other Name\nx = 1\n": "not a valid region marker",
            "# region: other\nx = 1\n": "region other is not closed",
            "# endregion\n": "endregion closes no region",
            "# region: other\n\n# endregion\n": "region other is empty",
            "# region: hello_route\nx = 1\n# endregion\n": "region hello_route is already defined",
        }
        for text, message in cases.items():
            with self.subTest(message=message):
                self.write("examples/python/hello/other.py", text)
                status, output = self.run_docs("check")
                assert status == 1, output
                assert message in output, output

    def test_examples_can_reuse_a_name(self) -> None:
        """Each example directory has its own names."""
        self.write("examples/python/auth/key.py", "# region: hello_route\nauth()\n# endregion\n")
        assert self.run_docs("render")[0] == 0
        assert self.read("docs/snippets/python/auth/hello_route.md") == "```python\nauth()\n```\n"
        assert "app = App()" in self.read(SNIPPET)

    def test_marker_syntax_of_each_language(self) -> None:
        """Every comment style works, regions nest, and a marker can protect itself from the formatter."""
        self.write("examples/rust/nested/tests/a.rs", "// region: outer ~keep\nlet a = 1;\n// region: inner\nlet b = 2;\n"
                   "// endregion\n// endregion ~keep\n")  # fmt: skip
        self.write("examples/sql/a.sql", "-- region: query\nSELECT 1;\n-- endregion\n")
        self.write("examples/java/pom.xml", "<!-- region: dependency -->\n<a/>\n<!-- endregion -->\n")
        assert self.run_docs("render")[0] == 0
        assert self.read("docs/snippets/rust/nested/outer.md") == "```rust\nlet a = 1;\nlet b = 2;\n```\n"
        assert self.read("docs/snippets/rust/nested/inner.md") == "```rust\nlet b = 2;\n```\n"
        assert self.read("docs/snippets/sql/query.md") == "```sql\nSELECT 1;\n```\n"
        assert self.read("docs/snippets/java/dependency.md") == "```xml\n<a/>\n```\n"

    def test_no_region_and_no_variable_is_an_error(self) -> None:
        """A check that found nothing to check does not pass."""
        for path in self.root.glob("examples/**/*.*"):
            path.write_text("print()\n", encoding="utf-8")
        status, output = self.run_docs("check")
        assert status == NOTHING_CHECKED, output
        assert "found no region to check" in output

    def test_list_of_old_blocks_only_shrinks(self) -> None:
        """A listed block passes, a changed one fails, and `render` removes finished entries but adds none."""
        self.append(GUIDE, "\n```python\nold()\n```\n")
        self.write(UNSOURCED, f"{GUIDE} 000000000000\n")
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "finished entries" in output
        self.write(UNSOURCED, f"{GUIDE} {self.digest('python', 'old()\n')}\n")
        assert self.run_docs("check")[0] == 0
        self.append(GUIDE, "\n```python\nold()\n```\n")
        self.assert_reported(f"{GUIDE}:13: python block is not a region")
        self.write(GUIDE, self.read(GUIDE).replace("old()", "new()"))
        assert self.run_docs("render")[0] == 0
        assert not self.read(UNSOURCED)
        assert self.run_docs("check")[0] == 1

    def test_list_of_old_blocks_has_a_limit(self) -> None:
        """A new block does not pass by adding its entry to a list that is full."""
        sys.path.insert(0, str(SCRIPT.parent))
        import docs_build  # noqa: PLC0415

        limit = docs_build.UNSOURCED_LIMIT
        self.append(GUIDE, "\n```python\nold()\n```\n" * limit)
        self.write(UNSOURCED, f"{GUIDE} {self.digest('python', 'old()\n')}\n" * limit)
        status, output = self.run_docs("check")
        assert status == 0, output
        self.append(GUIDE, "\n```python\nnew()\n```\n")
        self.append(UNSOURCED, f"{GUIDE} {self.digest('python', 'new()\n')}\n")
        self.assert_reported(f"holds {limit + 1} entries, more than the {limit}")
        committed = (ROOT / UNSOURCED).read_text(encoding="utf-8").splitlines()
        assert len(committed) <= limit

    @staticmethod
    def digest(language: str, code: str) -> str:
        """The entry of one block."""
        sys.path.insert(0, str(SCRIPT.parent))
        import docs_regions  # noqa: PLC0415

        return docs_regions.CodeBlock(language, "", code, 1).digest

    def test_typed_version_fails(self) -> None:
        """The workspace version, an old one and a constraint on either are reported."""
        cases = (
            *("0.18.0", "v0.18.0", "0.17.2", "~> 0.18", "spikard@0.18", "archive/v0.18.0.tar.gz", "v0.18"),
            *(
                "0.18.0-rc.1",
                "0.18.0-aarch64",
                "spikard-ffi-0.18.0-x86_64-unknown-linux-gnu.tar.gz",
                "spikard-ffi-0.18",
            ),
            *('spikard = "0.18"', 'spikard = { version = "0.18" }', 'spikard-core = "0.18"', '"@spikard/node": "0.18"'),
            *("spikard==0.18", ">=0.18", "spikard >= 0.18", "spikard~=0.18", "npm:~0.18"),
        )
        for text in cases:
            with self.subTest(text=text):
                before = self.read(GUIDE)
                self.append(GUIDE, f"\nInstall {text} now.\n")
                self.assert_reported(f"{GUIDE}:9: typed version")
                self.write(GUIDE, before)

    def test_other_numbers_pass(self) -> None:
        """Addresses, other software and the 1.0.0 milestone are not versions of the workspace."""
        self.append(
            GUIDE,
            '\n127.0.0.1, OpenAPI 3.1.0, Zig 0.18, 10.18.0, 0.18.01, 0.18.0.1, dev0.18, axum = "0.18", '
            'minimum_zig_version = "0.18" and before 1.0.0.\n',
        )
        status, output = self.run_docs("check")
        assert status == 0, output

    def test_a_link_to_a_migration_guide_types_no_version(self) -> None:
        """The file name of the guide holds the versions, and the text around the link is still checked."""
        self.append(GUIDE, "\nSee the [migration note](../migration/v0.18-to-v0.19.md).\n")
        status, output = self.run_docs("check")
        assert status == 0, output
        self.append(GUIDE, "Install v0.18, see [the note](../migration/v0.18-to-v0.19.md).\n")
        self.assert_reported(f"{GUIDE}:10: typed version")

    def test_a_readme_with_one_blank_line_of_two_holds_the_quickstart(self) -> None:
        """`alef readme` keeps one blank line of a run, and every other line must be there."""
        program = "import os\n\n\ndef main():\n    pass\n"
        self.write("examples/python/hello-world/app.py", f"# region: app\n{program}# endregion\n")
        assert self.run_docs("render")[0] == 0
        readme = "packages/python/README.md"
        self.write(readme, f"# Package\n\n```python\n{program}```\n".replace("\n\n\n", "\n\n"))
        _, output = self.run_docs("check")
        assert f"{readme}: does not contain" not in output, output
        self.replace(readme, "    pass\n", "")
        _, output = self.run_docs("check")
        assert f"{readme}: does not contain" in output, output

    def test_unknown_variable_fails(self) -> None:
        """A variable without a value never reaches the site."""
        self.append(GUIDE, "\n{{ package.cobol }}\n")
        self.assert_reported(f"{GUIDE}: unknown variable {{{{ package.cobol }}}}")

    def test_region_with_braces_is_published_as_it_is(self) -> None:
        """Braces in a region are code: they are no variable, and a variable name in them is not replaced."""
        code = 'print(f"{{ {n} }}", "{{ version }}", "{{ x }}")'
        self.replace(APP, "app.run()", code)
        assert self.run_docs("render")[0] == 0
        status, output = self.run_docs("check")
        assert status == 0, output
        assert code in self.read("README.md")
        self.write("tools/zensical", STUB.format(python=sys.executable))
        (self.root / "tools/zensical").chmod(0o755)
        status, output = self.run_docs("build", path=str(self.root / "tools"))
        assert status == 0, output
        assert code in self.read(f"target/docs-site/{SNIPPET}")
        self.write(GUIDE, self.read(GUIDE).replace("ls", "ls {{ version }}"))
        assert self.run_docs("build", path=str(self.root / "tools"))[0] == 0
        assert "ls 0.18.0" in self.read(f"target/docs-site/{GUIDE}")

    def test_files_that_disagree_fail(self) -> None:
        """The release tables, the manifests and alef.toml state the same values."""
        cases = (
            ("platforms.toml", 'runtimes = ["3.11", ', "runtimes = [", "python starts at 3.12"),
            ("alef.toml", 'package_name = "spikard"\n', 'package_name = "other"\n', "README names other, not spikard"),
            ("README.md", "<badge>", "<other>", "README.md: out of date"),
            (FACTS, "3.11", "3.10", f"{FACTS}: out of date"),
        )
        for name, old, new, message in cases:
            with self.subTest(message=message):
                before = self.read(name)
                self.replace(name, old, new)
                self.assert_reported(message)
                self.write(name, before)

    def test_missing_source_fails(self) -> None:
        """Without the release tables, a tier or a manifest value there are no facts."""
        for name, old, message in (
            ("platforms.toml", 'otp = "25"\n', "`languages.elixir` states no minimum `otp`"),
            ("alef.toml", "tier = 2\n", "alef.toml: no `tier` for ffi"),
            ("scripts/ci/release/tier_versions.py", '"ffi", "php"', "TAG_VERSIONED must name languages"),
        ):
            before = self.read(name)
            self.replace(name, old, "")
            status, output = self.run_docs("check")
            assert status == 1, output
            assert message in output, output
            self.write(name, before)
        self.replace("packages/go/go.mod", "go 1.27", "")
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "packages/go/go.mod states no minimum version for go" in output
        (self.root / "platforms.toml").unlink()
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "platforms.toml is missing" in output

    def test_published_versions_follow_the_tier(self) -> None:
        """From 1.0.0 a Tier 2 or Tier 3 package is installed by its pre-release version, unless its tag names it."""
        self.append("alef.toml", '[crates.readme.languages.elixir]\ntier = 2\npackage_name = "spikard"\n')
        cases = (
            ("0.18.0", "0.18.0", "~> 0.18"),
            ("1.0.0-rc.1", "1.0.0-rc.1", "~> 1.0.0-rc.1"),
            ("1.2.3", "1.2.3-rc.100", "~> 1.2.3-rc.100"),
        )
        for version, marked, requirement in cases:
            with self.subTest(version=version):
                self.write("Cargo.toml", cargo(version))
                sys.path.insert(0, str(SCRIPT.parent))
                import docs_facts

                facts = docs_facts.load(self.root)
                assert facts["published.python"] == version
                assert facts["published.c"] == version
                assert facts["published.elixir"] == marked
                assert facts["requirement.elixir"] == requirement

    def test_install_page_names_the_published_version_of_each_preview_binding(self) -> None:
        """The commands of the committed page that would not resolve a pre-release name one."""
        page = (ROOT / "docs/getting-started/installation.md").read_text(encoding="utf-8")
        for command in (
            "go get {{ package.go }}@v{{ published.go }}",
            "<version>{{ published.java }}</version>",
            "dotnet add package {{ package.csharp }} --version {{ published.csharp }}",
            '{:{{ package.elixir }}, "{{ requirement.elixir }}"}',
            "{{ package.kotlin }}:{{ published.kotlin }}",
            "{{ package.dart }}: ^{{ published.dart }}",
            "pnpm add {{ package.wasm }}@{{ published.wasm }}",
        ):
            with self.subTest(command=command):
                assert command in page

    def test_build_puts_a_new_version_on_every_page(self) -> None:
        """A version bump changes the built pages without an edit to them."""
        tools = self.stub_zensical()
        self.append(GUIDE, '\n--8<-- "CHANGELOG.md"\n')
        page = self.read(INSTALL)
        for version in ("0.18.0", "0.19.0-rc.1"):
            with self.subTest(version=version):
                self.write("Cargo.toml", cargo(version))
                status, output = self.run_docs("build", "--strict", path=tools)
                assert status == 0, output
                assert "stub build --clean --strict" in output
                built = self.read("site/getting-started/installation/index.html")
                assert f'spikard = "{version}"' in built
                assert "Python 3.11" in built
                assert "Python, TypeScript/Node\n" in built
                assert self.read("target/docs-site/CHANGELOG.md") == self.read("CHANGELOG.md")
        assert self.read(INSTALL) == page
        moved = self.read("site/reference/feature-parity/index.html")
        assert 'content="0; url=../../reference/support-matrix/"' in moved

    def test_build_stops_when_the_check_fails(self) -> None:
        """No site is built from an unsourced page."""
        self.append(GUIDE, "\n```python\napp.get()\n```\n")
        status, output = self.run_docs("build")
        assert status == 1, output
        assert not (self.root / "site").exists()


class ProblemPageTests(DocsTree):
    """The build of a site without the page of a problem type."""

    def test_build_needs_a_page_for_every_problem_type(self) -> None:
        """A type URI is an address of the site, also when it is not in the registry or not under the site."""
        tools = self.stub_zensical()
        status, output = self.run_docs("build", path=tools)
        assert status == 0, output
        assert "problems 2 type URIs compared" in output
        for slug in ("not-found", "json-error"):
            with self.subTest(slug=slug):
                page = self.root / f"docs/errors/{slug}.md"
                text = page.read_text(encoding="utf-8")
                page.unlink()
                status, output = self.run_docs("build", path=tools)
                assert status == 1, output
                assert f"https://example.com/test/errors/{slug}: the site has no page" in output
                assert output.count("the site has no page") == 1, output
                page.write_text(text, encoding="utf-8")
        self.replace("zensical.toml", "https://example.com/test", "https://example.com/moved")
        status, output = self.run_docs("build", path=tools)
        assert status == 1, output
        assert output.count("the site has no page") == len(("not-found", "json-error")), output

    def test_build_fails_without_a_problem_type_to_check(self) -> None:
        """A registry that the pattern no longer matches is an error, not a pass."""
        self.replace("crates/spikard-core/src/problem_code.rs", "slug:", "path:")
        status, output = self.run_docs("build", path=self.stub_zensical())
        assert status == 1, output
        assert "found no type URI of a problem to check" in output


class SnippetCheckTests(DocsTree):
    """The check of the symbols that the code blocks use."""

    def test_symbol_check_reads_only_hand_written_code(self) -> None:
        """An unknown symbol fails in a typed block, and not in the region of a program that a test runs."""
        root = self.root / "symbols"
        root.mkdir()
        for name in ("packages", "crates"):
            (root / name).symlink_to(ROOT / name)
        self.write("symbols/alef.toml", "")
        self.write("symbols/examples/python/a/app.py", "# region: app\nfrom spikard import NoSuchName\n# endregion\n")
        self.write("symbols/docs/snippets/python/a/app.md", "```python\nfrom spikard import NoSuchName\n```\n")
        page = '--8<-- "snippets/python/a/app.md"\n\n```python\nfrom spikard import {name}\n```\n'
        self.write(
            "symbols/docs/other.md",
            '```typescript\nimport { App } from "@spikard/node";\n```\n\n'
            '```ruby\nrequire "spikard"\n```\n\n'
            "```php\n<?php\n\n$app = new App();\n```\n\n"
            "```rust\nuse spikard::App;\n```\n",
        )
        for name, expected in (("App", 0), ("NoSuchName", 1)):
            with self.subTest(name=name):
                self.write("symbols/docs/index.md", page.format(name=name))
                command = [sys.executable, str(SNIPPET_CHECK), "--root", str(root)]
                result = subprocess.run(command, capture_output=True, text=True, check=False)  # noqa: S603
                assert result.returncode == expected, result.stdout + result.stderr
                assert "tested   1 snippets" in result.stdout
                assert ("docs/index.md" in result.stdout) == bool(expected)


if __name__ == "__main__":
    unittest.main()
