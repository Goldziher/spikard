"""Compare the dependencies of scaffolded manifests with registry answers, without a network."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import re
import tempfile
import unittest
import urllib.error
from pathlib import Path
from unittest import mock

CRATE_DIR = Path(__file__).resolve().parents[2]
SCRIPT = CRATE_DIR / "scripts" / "check_scaffold_registry.py"
VERSION = "1.2.3-rc.4"

# ~keep The template of each scaffold, read from its Rust source so that the two cannot drift apart.
SOURCES = {
    "python": ("python.rs", "PYTHON"),
    "typescript": ("typescript.rs", "TYPESCRIPT"),
    "rust": ("rust_lang.rs", "RUST"),
    "ruby": ("ruby.rs", "RUBY"),
    "php": ("php.rs", "PHP"),
    "elixir": ("elixir.rs", "ELIXIR"),
}

ANSWERS = {
    "python": {"releases": {"1.2.3rc4": []}},
    "typescript": {"versions": {VERSION: {}}},
    "rust": {"versions": [{"num": VERSION}]},
    "ruby": [{"number": "1.2.3.pre.rc.4"}],
    "php": {"packages": {"goldziher/spikard": [{"version": f"v{VERSION}"}]}},
    "elixir": {"releases": [{"version": VERSION}]},
}


def load_script() -> object:
    """Import the script by its path."""
    spec = importlib.util.spec_from_file_location("check_scaffold_registry", SCRIPT)
    assert spec is not None and spec.loader is not None
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


script = load_script()


def package(constant: str) -> str:
    """Return the package name in the coordinates table."""
    table = (CRATE_DIR / "src" / "coordinates" / "table.rs").read_text(encoding="utf-8")
    match = re.search(rf'pub const {constant}: .*?package: "([^"]+)"', table, re.DOTALL)
    assert match is not None
    return match[1]


def manifest(language: str) -> str:
    """Return the lines of a scaffold template that name the package, filled in as `spikard init` does."""
    file_name, constant = SOURCES[language]
    source = (CRATE_DIR / "src" / "init" / file_name).read_text(encoding="utf-8")
    lines = [line for line in source.splitlines() if "{spikard}" in line]
    text = "\n".join(lines).replace("{{", "\0").replace("}}", "\1")
    text = text.replace("{spikard}", package(constant)).replace("{PACKAGE_VERSION}", VERSION)
    return text.replace("\0", "{").replace("\1", "}")


class CheckScaffoldRegistryTests(unittest.TestCase):
    """The scaffolded dependency is found and compared with the published versions."""

    def scaffold(self, command: list[object], **_: object) -> None:
        """Write the manifest that the CLI would write."""
        language = str(command[command.index("--lang") + 1])
        project = Path(str(command[command.index("--root") + 1])) / str(command[command.index("--dir") + 1]) / "demo"
        project.mkdir(parents=True)
        (project / script.SCAFFOLDS[language].manifest).write_text(manifest(language), encoding="utf-8")

    def test_every_scaffold_names_one_dependency(self) -> None:
        """Every pattern matches the template of its language."""
        assert set(script.SCAFFOLDS) == set(SOURCES)
        for language, scaffold in script.SCAFFOLDS.items():
            with (
                self.subTest(language),
                tempfile.TemporaryDirectory() as directory,
                mock.patch.object(script.subprocess, "run", self.scaffold),
            ):
                found = script.scaffolded_dependency(Path("spikard"), language, scaffold, Path(directory))
                assert found == (package(SOURCES[language][1]), VERSION)

    def test_a_manifest_without_the_dependency_is_an_error(self) -> None:
        """An empty match is a failure and not a pass."""

        def write_nothing(command: list[object], **_: object) -> None:
            self.scaffold(command)
            root = Path(str(command[command.index("--root") + 1]))
            next(root.rglob("Gemfile")).write_text("source 'x'\n", encoding="utf-8")

        with (
            tempfile.TemporaryDirectory() as directory,
            mock.patch.object(script.subprocess, "run", write_nothing),
        ):
            message = ""
            try:
                script.scaffolded_dependency(Path("spikard"), "ruby", script.SCAFFOLDS["ruby"], Path(directory))
            except SystemExit as error:
                message = str(error)
            assert "0 spikard dependencies" in message

    def answer(self, language: str) -> object:
        """Return what `check` says when the registry gives the answer in `ANSWERS`."""
        body = contextlib.nullcontext(io.StringIO(script.json.dumps(ANSWERS[language])))
        return mock.patch.object(script.urllib.request, "urlopen", return_value=body)

    def test_a_published_version_resolves_in_every_registry(self) -> None:
        """The spelling of a pre-release differs between registries."""
        for language in script.SCAFFOLDS:
            name = package(SOURCES[language][1])
            with self.subTest(language), self.answer(language):
                assert script.check(language, name, VERSION)[0] == script.RESOLVED
            with self.subTest(language), self.answer(language):
                result, message = script.check(language, name, "9.9.9")
                assert (result, "not in version" in message) == (script.MISSING, True)
            with self.subTest(language), self.answer(language):
                assert script.check(language, name, None)[0] == script.RESOLVED

    def test_an_unknown_package_is_reported_without_a_retry(self) -> None:
        """A registry that answers 404 says that the name is wrong."""
        error = urllib.error.HTTPError("https://registry.example", 404, "Not Found", None, None)
        with mock.patch.object(script.urllib.request, "urlopen", side_effect=error) as urlopen:
            result, message = script.check("ruby", "spikard", None)
        assert (result, urlopen.call_count) == (script.MISSING, 1)
        assert "no package spikard" in message

    def test_a_registry_that_does_not_answer_is_retried_and_reported_apart(self) -> None:
        """A server error and a lost connection say nothing about the package."""
        for error in (
            urllib.error.HTTPError("https://registry.example", 503, "Unavailable", None, None),
            urllib.error.URLError("timed out"),
        ):
            with (
                self.subTest(error=str(error)),
                mock.patch.object(script.time, "sleep"),
                mock.patch.object(script.urllib.request, "urlopen", side_effect=error) as urlopen,
            ):
                assert script.check("ruby", "spikard", None)[0] == script.UNANSWERED
                assert urlopen.call_count == script.ATTEMPTS

    def test_an_answer_of_the_wrong_shape_is_retried_and_reported_apart(self) -> None:
        """A reply without the expected types says nothing about the package."""
        for body in ("null", '{"releases": null}'):
            with (
                self.subTest(body=body),
                mock.patch.object(script.time, "sleep"),
                mock.patch.object(
                    script.urllib.request,
                    "urlopen",
                    side_effect=lambda *_, reply=body, **__: contextlib.nullcontext(io.StringIO(reply)),
                ) as urlopen,
            ):
                assert script.check("python", "spikard", None)[0] == script.UNANSWERED
                assert urlopen.call_count == script.ATTEMPTS

    def run_main(self, results: list[str], *arguments: str) -> tuple[int, str, list[str | None]]:
        """Run the script with one result per language; return the exit code, the output and the versions asked."""
        output, versions = io.StringIO(), []

        def check(_: str, __: str, version: str | None) -> tuple[str, str]:
            versions.append(version)
            return results[len(versions) - 1], "message"

        with (
            mock.patch.object(script.subprocess, "run", self.scaffold),
            mock.patch.object(script, "check", check),
            contextlib.redirect_stdout(output),
        ):
            code = script.main([*arguments, "spikard"])
        return code, output.getvalue(), versions

    def test_the_count_is_printed_and_the_exit_code_tells_the_results_apart(self) -> None:
        """A missing package outweighs a registry that did not answer."""
        ok, missing, silent = script.RESOLVED, script.MISSING, script.UNANSWERED
        count = len(script.SCAFFOLDS)
        for results, expected in (
            ([ok] * count, 0),
            ([missing] + [silent] * (count - 1), script.EXIT_MISSING),
            ([ok] * (count - 1) + [silent], script.EXIT_UNANSWERED),
        ):
            with self.subTest(results=results):
                code, output, _ = self.run_main(results)
                assert code == expected
                assert f"examined {count} languages" in output

    def test_only_the_names_are_asked_for_on_request(self) -> None:
        """A version that is not released yet cannot fail a pull request."""
        count = len(script.SCAFFOLDS)
        assert self.run_main([script.RESOLVED] * count, "--names-only")[2] == [None] * count
        assert self.run_main([script.RESOLVED] * count)[2] == [VERSION] * count

    def test_examining_no_language_fails(self) -> None:
        """An empty table is not a pass."""
        with mock.patch.object(script, "SCAFFOLDS", {}):
            code, output, _ = self.run_main([])
        assert code == script.EXIT_MISSING
        assert "examined 0 languages" in output


if __name__ == "__main__":
    unittest.main()
