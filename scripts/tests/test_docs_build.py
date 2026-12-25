"""Show that the docs build passes on sourced pages and fails on each block, version or value that has no source."""

import json
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/docs_build.py"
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
    "Package.swift": "// swift-tools-version: 6.2\n.macOS(.v26),\n",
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
PLATFORMS = '[bindings.python]\ntier = 1\nruntimes = ["3.11", "3.12"]\n\n' + "\n".join(
    f"[registries.{name}]\npackages = {json.dumps(packages)}\n" for name, packages in REGISTRIES.items()
)
STUB = """#!{python}
import pathlib, sys
site = pathlib.Path("site/getting-started/installation")
site.mkdir(parents=True)
(site / "index.html").write_text(pathlib.Path("docs/getting-started/installation.md").read_text())
print("stub", *sys.argv[1:])
"""


def cargo(version: str) -> str:
    """The workspace manifest with one version."""
    return f'[workspace.package]\nversion = "{version}"\nrust-version = "1.99"\n'


class DocsBuildTests(unittest.TestCase):
    """Build a small tree that passes, then break one source per case."""

    def setUp(self) -> None:
        """Write an example, the pages that use it, and the files that hold the facts."""
        directory = tempfile.TemporaryDirectory(prefix="docs-build-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.write("Cargo.toml", cargo("0.18.0"))
        self.write("CHANGELOG.md", "# Changelog\n\n## [0.18.0]\n\n## [0.17.2]\n")
        self.write("platforms.toml", PLATFORMS)
        self.write("zensical.toml", '[project]\nsite_name = "Test"\n')
        for name, text in MANIFESTS.items():
            self.write(name, text)
        self.write(
            "alef.toml",
            '[[crates]]\n[crates.readme.languages.python]\ntemplate = "python.md"\npackage_name = "spikard"\n'
            'snippets = { hello_route = "hello/hello_route.md" }\n',
        )
        self.write("templates/readme/partials/badges.html.jinja", "<badge>\n")
        self.write(
            "templates/readme/partials/tier.md.jinja",
            '{% if language in ["python", "typescript"] %}\n>\n> **Binding tier 1.**\n'
            '{% elif language == "ffi" %}\n>\n> **Binding tier 2: preview.**\n{% endif %}\n',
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
        self.write("docs/llms.txt", "{{ package.kotlin }}:{{ version }}\n")
        assert self.run_docs("render")[0] == 0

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

    def assert_reported(self, message: str) -> None:
        """The check fails and names the problem, and nothing else."""
        status, output = self.run_docs("check")
        assert status == 1, output
        assert message in output, output
        assert "\n1 problems\n" in output, output

    def test_sourced_tree_passes_and_prints_its_counts(self) -> None:
        """The check passes, and says how much it looked at."""
        status, output = self.run_docs("check")
        assert status == 0, output
        assert "regions  1 extracted from 1 example files" in output
        assert "pages    6 checked" in output
        assert "1 from a region, 2 shell, configuration or output" in output

    def test_region_is_extracted_without_its_indentation(self) -> None:
        """The snippet and the README hold the code of the region, without the markers."""
        code = "```python\napp = App()\n\napp.run()\n```\n"
        assert self.read(SNIPPET) == code
        assert self.read("README.md") == f"<badge>\n`example.com/go`\n\n{code}"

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
        self.write("examples/python/auth/app.py", "# region: hello_route\nauth()\n# endregion\n")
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
        self.write(APP, "print()\n")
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

    @staticmethod
    def digest(language: str, code: str) -> str:
        """The entry of one block."""
        sys.path.insert(0, str(SCRIPT.parent))
        import docs_regions  # noqa: PLC0415

        return docs_regions.CodeBlock(language, "", code, 1).digest

    def test_typed_version_fails(self) -> None:
        """The workspace version, an old one and a constraint on either are reported."""
        for text in ("0.18.0", "v0.18.0", "0.17.2", "~> 0.18", "spikard@0.18", "archive/v0.18.0.tar.gz"):
            with self.subTest(text=text):
                before = self.read(GUIDE)
                self.append(GUIDE, f"\nInstall {text} now.\n")
                self.assert_reported(f"{GUIDE}:9: typed version")
                self.write(GUIDE, before)

    def test_other_numbers_pass(self) -> None:
        """Addresses, other software and the 1.0.0 milestone are not versions of the workspace."""
        self.append(GUIDE, "\n127.0.0.1, OpenAPI 3.1.0, Zig 0.18, 10.18.0, 0.18.01 and before 1.0.0.\n")
        status, output = self.run_docs("check")
        assert status == 0, output

    def test_unknown_variable_fails(self) -> None:
        """A variable without a value never reaches the site."""
        self.append(GUIDE, "\n{{ package.cobol }}\n")
        self.assert_reported(f"{GUIDE}: unknown variable {{{{ package.cobol }}}}")

    def test_files_that_disagree_fail(self) -> None:
        """The release tables, the manifests, the tier notice and alef.toml state the same values."""
        cases = (
            ("platforms.toml", 'runtimes = ["3.11", ', "runtimes = [", "python starts at 3.12"),
            ("platforms.toml", "tier = 1", "tier = 2", "python is tier 1, but platforms.toml says 2"),
            ("alef.toml", 'package_name = "spikard"', 'package_name = "other"', "README names other, not spikard"),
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
        """Without the release tables or a manifest value there are no facts."""
        self.replace("packages/go/go.mod", "go 1.27", "")
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "packages/go/go.mod states no minimum version for go" in output
        (self.root / "platforms.toml").unlink()
        status, output = self.run_docs("check")
        assert status == 1, output
        assert "platforms.toml is missing" in output

    def test_build_puts_a_new_version_on_every_page(self) -> None:
        """A version bump changes the built pages without an edit to them."""
        tools = self.root / "tools"
        self.write("tools/zensical", STUB.format(python=sys.executable))
        (tools / "zensical").chmod(0o755)
        self.append(GUIDE, '\n--8<-- "CHANGELOG.md"\n')
        page = self.read(INSTALL)
        for version in ("0.18.0", "0.19.0-rc.1"):
            with self.subTest(version=version):
                self.write("Cargo.toml", cargo(version))
                status, output = self.run_docs("build", "--strict", path=str(tools))
                assert status == 0, output
                assert "stub build --clean --strict" in output
                built = self.read("site/getting-started/installation/index.html")
                assert f'spikard = "{version}"' in built
                assert "Python 3.11" in built
                assert "Python, TypeScript/Node\n" in built
                assert self.read("target/docs-site/docs/llms.txt") == f"dev.spikard:spikard-kotlin:{version}\n"
                assert self.read("target/docs-site/CHANGELOG.md") == self.read("CHANGELOG.md")
        assert self.read(INSTALL) == page

    def test_build_stops_when_the_check_fails(self) -> None:
        """No site is built from an unsourced page."""
        self.append(GUIDE, "\n```python\napp.get()\n```\n")
        status, output = self.run_docs("build")
        assert status == 1, output
        assert not (self.root / "site").exists()


if __name__ == "__main__":
    unittest.main()
