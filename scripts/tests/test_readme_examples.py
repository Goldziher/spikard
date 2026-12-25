"""Show that the README examples check passes on the committed README and fails on each broken example."""

import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/readme_examples_check.py"
# Everything the check reads: the README, and the files that show what the two packages export. ~keep
SOURCES = ("packages/python/spikard", "crates/spikard-node")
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

    def check(self, root: Path) -> tuple[int, str]:
        """Run the check and return its exit status and output."""
        command = [sys.executable, str(SCRIPT), "--root", str(root)]
        result = subprocess.run(command, capture_output=True, text=True, check=False)
        return result.returncode, result.stdout + result.stderr

    def check_examples(self, python: str, typescript: str) -> tuple[int, str]:
        """Check a README that holds these two examples."""
        blocks = f"```python\n{python}```\n\n```typescript\n{typescript}```\n"
        (self.root / "README.md").write_text(f"# Title\n\n{SECTION}\n{blocks}\n## Next\n", encoding="utf-8")
        return self.check(self.root)

    def test_committed_readme_passes(self) -> None:
        """The examples of the committed README use only what the packages export."""
        code, output = self.check(ROOT)
        assert code == 0, output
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

    def test_missing_example_fails(self) -> None:
        """A README without the section exits with its own status."""
        (self.root / "README.md").write_text("# Title\n", encoding="utf-8")
        code, output = self.check(self.root)
        assert code == MISSING_EXAMPLE, output


if __name__ == "__main__":
    unittest.main()
