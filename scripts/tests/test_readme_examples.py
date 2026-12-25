"""Show that the README examples check passes on the committed README and fails on each broken example."""

import shutil
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/readme_examples_check.py"
# Everything the check reads next to the two pages: the source of the first example, its snippets, and the files
# that show what the two packages export. ~keep
FIRST_EXAMPLE = "examples/python/openapi"
SOURCES = ("packages/python/spikard", "crates/spikard-node", FIRST_EXAMPLE, "docs/snippets/python/openapi")
FIRST_SECTION = "## From a specification to a handler\n"
INDEX = "docs/index.md"
SECTION = "## Quick example\n"
PYTHON = """\
from spikard import App

app = App()


@app.get("/hello")
async def hello():
    return {"message": "Hello"}


if __name__ == "__main__":
    app.run()
"""
TYPESCRIPT = """\
import { App } from "@spikard/node";

const app = new App();
app.get("/hello", async () => ({ content: { message: "Hello" } }));
app.run();
"""
MISSING_EXAMPLE = 2


class ReadmeExamplesTests(unittest.TestCase):
    """Check a README next to the real packages, so a missing symbol is really missing."""

    def setUp(self) -> None:
        """Link the packages into an empty tree."""
        directory = tempfile.TemporaryDirectory(prefix="readme-examples-")
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        for source in SOURCES:
            (self.root / source).parent.mkdir(parents=True, exist_ok=True)
            (self.root / source).symlink_to(ROOT / source)
        shutil.copy(ROOT / INDEX, self.root / INDEX)
        section = (ROOT / "README.md").read_text(encoding="utf-8").split(FIRST_SECTION)[1].split("\n## ")[0]
        self.first = f"{FIRST_SECTION}{section}\n"

    def check(self, root: Path) -> tuple[int, str]:
        """Run the check and return its exit status and output."""
        command = [sys.executable, str(SCRIPT), "--root", str(root)]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        return result.returncode, result.stdout + result.stderr

    def check_examples(self, python: str, typescript: str) -> tuple[int, str]:
        """Check a README that holds these two examples."""
        blocks = f"```python\n{python}```\n\n```typescript\n{typescript}```\n"
        (self.root / "README.md").write_text(
            f"# Title\n\n{self.first}\n{SECTION}\n{blocks}\n## Next\n", encoding="utf-8"
        )
        return self.check(self.root)

    def test_committed_readme_passes(self) -> None:
        """The examples of the committed README use only what the packages export."""
        code, output = self.check(ROOT)
        assert code == 0, output
        assert "compared 3 blocks of the first example in 2 pages" in output
        assert "checked 2 examples, 0 problems" in output

    def test_valid_examples_pass(self) -> None:
        """The unmodified examples of this test have no problem, so each failure below has one cause."""
        code, output = self.check_examples(PYTHON, TYPESCRIPT)
        assert code == 0, output

    def test_python_import_of_a_missing_symbol_fails(self) -> None:
        """The class that the README once imported does not exist."""
        code, output = self.check_examples(PYTHON.replace("App", "Spikard"), TYPESCRIPT)
        assert code == 1, output
        assert "README.md python example" in output
        assert "Spikard" in output

    def test_typescript_import_of_a_missing_symbol_fails(self) -> None:
        """The same class does not exist in the npm package either."""
        code, output = self.check_examples(PYTHON, TYPESCRIPT.replace("App", "Spikard"))
        assert code == 1, output
        assert "README.md typescript example" in output
        assert "Spikard" in output

    def test_run_with_an_argument_fails(self) -> None:
        """`run` takes no argument."""
        code, output = self.check_examples(PYTHON.replace("app.run()", "app.run(port=8000)"), TYPESCRIPT)
        assert code == 1, output
        assert "run" in output

    def test_a_changed_block_of_the_first_example_fails(self) -> None:
        """Each of the three blocks is compared with its source."""
        original = self.first
        changes = (("quantity]", "amount]", 1), ("--dto msgspec ", "", 2), ("async def create_order", "def order", 3))
        for old, new, block in changes:
            with self.subTest(block=block):
                assert old in original
                self.first = original.replace(old, new)
                code, output = self.check_examples(PYTHON, TYPESCRIPT)
                assert code == 1, output
                assert f"README.md: code block {block} is not" in output
                assert "3 problems" not in output

    def test_another_example_before_the_first_one_fails(self) -> None:
        """The way from a document to a handler is what a reader sees first."""
        self.first = f"```bash\nspikard --version\n```\n\n{self.first}"
        code, output = self.check_examples(PYTHON, TYPESCRIPT)
        assert code == 1, output
        assert "README.md: code block 1 is not the yaml block" in output

    def test_a_first_page_without_the_example_fails(self) -> None:
        """The documentation site starts with the same example."""
        index = (self.root / INDEX).read_text(encoding="utf-8")
        (self.root / INDEX).write_text(index.replace("python/openapi/handlers.md", "python/hello-world/app.md"))
        code, output = self.check_examples(PYTHON, TYPESCRIPT)
        assert code == 1, output
        assert f"{INDEX}: code block 3 is not the python block" in output

    def test_a_first_example_without_a_source_fails(self) -> None:
        """Without the example there is nothing to compare with, which is not a pass."""
        (self.root / FIRST_EXAMPLE).unlink()
        code, output = self.check_examples(PYTHON, TYPESCRIPT)
        assert code == MISSING_EXAMPLE, output

    def test_missing_example_fails(self) -> None:
        """A README without the section exits with its own status."""
        (self.root / "README.md").write_text("# Title\n", encoding="utf-8")
        code, output = self.check(self.root)
        assert code == MISSING_EXAMPLE, output


if __name__ == "__main__":
    unittest.main()
