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
                assert script.check(language, name, VERSION) is None
            with self.subTest(language), self.answer(language):
                assert "not in version" in script.check(language, name, "9.9.9")

    def test_an_unknown_package_is_reported(self) -> None:
        """A registry that answers 404 is a problem, not a crash."""
        error = urllib.error.HTTPError("https://registry.example", 404, "Not Found", None, None)
        with mock.patch.object(script.urllib.request, "urlopen", side_effect=error):
            assert "no package spikard" in script.check("ruby", "spikard", VERSION)


if __name__ == "__main__":
    unittest.main()
