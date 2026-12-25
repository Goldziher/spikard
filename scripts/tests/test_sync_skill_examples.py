"""Check that the skill gets its programs from examples/, and that a missing or stale program is an error."""

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT / "scripts"))

import sync_skill_examples  # noqa: E402

SUFFIXES = {"python": ("py", "#"), "typescript": ("ts", "//"), "ruby": ("rb", "#"), "rust": ("rs", "//")}
EXPECTED_BLOCKS = len(sync_skill_examples.LANGUAGES) * len(sync_skill_examples.TOPICS)


def marked(name: str, language: str, code: str = "stale") -> str:
    """Return a block with its marker."""
    return f"<!-- example: {name} -->\n\n```{language}\n{code}\n```\n"


class SyncSkillExamplesTests(unittest.TestCase):
    """Use a repository of one region per language and topic for every case."""

    def setUp(self) -> None:
        """Create the examples and a skill whose blocks are stale."""
        directory = tempfile.TemporaryDirectory(prefix="skill-examples-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.references = self.root / sync_skill_examples.SKILL / "references"
        self.references.mkdir(parents=True)
        for language, (suffix, comment) in SUFFIXES.items():
            page = [f"# {language}\n"]
            for topic in sync_skill_examples.TOPICS:
                program = self.root / "examples" / language / topic / f"app.{suffix}"
                program.parent.mkdir(parents=True)
                program.write_text(f"{comment} region: app\n{language} {topic}\n{comment} endregion\n")
                page.append(marked(f"{language}/{topic}/app", language))
            page.append("The end.\n")
            (self.references / f"{language}.md").write_text("\n".join(page))

    def run_script(self, *arguments: str) -> tuple[int, str, str]:
        """Run the script on the temporary repository."""
        output, errors = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
            code = sync_skill_examples.main([*arguments, "--root", str(self.root)])
        return code, output.getvalue(), errors.getvalue()

    def assert_problem(self, message: str) -> None:
        """Expect the same problem with and without --check, and no change of a page."""
        before = {path: path.read_text() for path in self.references.iterdir()}
        for arguments in ((), ("--check",)):
            code, _, errors = self.run_script(*arguments)
            assert code == 1, arguments
            assert message in errors, errors
        assert before == {path: path.read_text() for path in self.references.iterdir()}

    def test_blocks_are_filled_and_then_pass_the_check(self) -> None:
        """A stale block fails the check, and passes it after the script ran."""
        code, _, errors = self.run_script("--check")
        assert code == 1
        assert errors.count("differs from examples/") == len(SUFFIXES)

        code, output, errors = self.run_script()
        assert code == 0, errors
        assert output.startswith(f"{EXPECTED_BLOCKS} blocks ")

        page = (self.references / "python.md").read_text()
        assert "```python\npython hello-world\n```\n" in page
        assert "stale" not in page
        assert page.endswith("The end.\n")
        assert self.run_script("--check")[0] == 0

    def test_a_changed_example_is_reported(self) -> None:
        """The check fails as soon as the program is another one."""
        assert self.run_script()[0] == 0
        (self.root / "examples/rust/auth/app.rs").write_text("// region: app\nchanged\n// endregion\n")
        code, _, errors = self.run_script("--check")
        assert code == 1
        assert "references/rust.md differs from examples/" in errors

    def test_a_region_that_does_not_exist_is_reported(self) -> None:
        """A wrong name does not empty the block."""
        page = self.references / "ruby.md"
        page.write_text(page.read_text() + marked("ruby/hello-world/other", "ruby"))
        self.assert_problem("examples/ has no region ruby/hello-world/other")

    def test_a_program_without_a_marker_is_reported(self) -> None:
        """A typed program has no source that CI runs."""
        page = self.references / "python.md"
        page.write_text(page.read_text() + "\n```python\ntyped()\n```\n")
        self.assert_problem("a python block without an example marker")

    def test_a_marker_without_a_block_is_reported(self) -> None:
        """A marker at the end of the page, or above a paragraph, fills nothing."""
        page = self.references / "python.md"
        text = page.read_text()
        for end in ("", "\nText.\n", "```python\n```\n"):
            page.write_text(f"{text}<!-- example: python/auth/app -->\n{end}")
            self.assert_problem("the marker needs an empty line and a code block below it")

    def test_a_misspelled_marker_is_reported(self) -> None:
        """A marker that is not recognized would leave the block without a check."""
        page = self.references / "python.md"
        page.write_text(page.read_text().replace("<!-- example: python/auth/app", "<!-- example python/auth/app"))
        self.assert_problem("not a valid example marker")

    def test_a_topic_that_a_language_lacks_is_reported(self) -> None:
        """Every language shows a route, validation, authentication, errors and tests."""
        page = self.references / "rust.md"
        page.write_text(page.read_text().replace(marked("rust/testing/app", "rust"), ""))
        self.assert_problem("no example rust/testing")

    def test_a_repository_without_examples_is_an_error(self) -> None:
        """Reading no region is not a pass."""
        for path in sorted((self.root / "examples").rglob("*"), reverse=True):
            path.unlink() if path.is_file() else path.rmdir()
        self.assert_problem("examples/ has no region python/hello-world/app")


if __name__ == "__main__":
    unittest.main()
