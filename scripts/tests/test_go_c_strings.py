"""Tests for `scripts/ci/go/check_c_strings.py`."""

from __future__ import annotations

import contextlib
import importlib.util
import io
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "ci" / "go" / "check_c_strings.py"
SPEC = importlib.util.spec_from_file_location("check_c_strings", SCRIPT)
assert SPEC is not None and SPEC.loader is not None
check_c_strings = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = check_c_strings
SPEC.loader.exec_module(check_c_strings)

DEFERRED = """func Get(path string) {
\tcPath := C.CString(path)
\tdefer C.free(unsafe.Pointer(cPath))
\tC.get(cPath)
}
"""

INLINE = """func Get(path string) {
\tC.get(C.CString(path))
}
"""

UNFREED = """func Get(path string) {
\tcPath := C.CString(path)
\tC.get(cPath)
}
"""

CALLBACK = """//export answer
func answer(request *C.char) *C.char {
\tcResponse := C.CString("{}")
\treturn cResponse
}
"""

RELEASE = """//export release
func release(response *C.char) {
\tC.free(unsafe.Pointer(response))
}
"""


class CheckSourceTest(unittest.TestCase):
    """Counts and problems of one source text."""

    def test_counts_a_deferred_free(self) -> None:
        """Counts a deferred free."""
        report = check_c_strings.check_source(DEFERRED)
        assert (report.allocations, report.matched, report.problems) == (1, 1, [])

    def test_rejects_an_inline_allocation(self) -> None:
        """Rejects an inline allocation."""
        report = check_c_strings.check_source(INLINE)
        assert (report.allocations, report.matched) == (1, 0)
        assert report.problems == ["2: C.CString is not bound to a variable, so nothing can free it"]

    def test_rejects_a_variable_that_is_never_freed(self) -> None:
        """Rejects a variable that is never freed."""
        report = check_c_strings.check_source(UNFREED)
        assert report.problems == ["2: cPath is never freed"]

    def test_a_free_in_another_function_does_not_count(self) -> None:
        """A free in another function does not count."""
        report = check_c_strings.check_source(UNFREED + "\n" + DEFERRED)
        assert (report.allocations, report.matched) == (2, 1)

    def test_a_returned_string_needs_an_exported_free(self) -> None:
        """A returned string needs an exported free."""
        assert check_c_strings.check_source(CALLBACK).problems == [
            "3: cResponse is returned to C, but no exported function frees it"
        ]
        report = check_c_strings.check_source(CALLBACK + "\n" + RELEASE)
        assert (report.allocations, report.matched, report.problems) == (1, 1, [])

    def test_an_allocation_outside_a_function_is_a_problem(self) -> None:
        """An allocation outside a function is a problem."""
        report = check_c_strings.check_source('var name = C.CString("name")\n')
        assert report.problems == ["1 C.CString call(s) outside a top-level function"]

    def test_a_comment_is_not_an_allocation(self) -> None:
        """A comment is not an allocation."""
        report = check_c_strings.check_source("// Allocate with C.CString(x).\n" + DEFERRED)
        assert (report.allocations, report.problems) == (1, [])


class CheckPackageTest(unittest.TestCase):
    """Output and exit code for a package directory."""

    def run_on(self, files: dict[str, str]) -> tuple[int, str]:
        """Check a package with these files and return the exit code and the output."""
        output = io.StringIO()
        with tempfile.TemporaryDirectory() as directory:
            for name, content in files.items():
                (Path(directory) / name).write_text(content, encoding="utf-8")
            with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
                code = check_c_strings.check_package(Path(directory))
        return code, output.getvalue()

    def test_prints_the_counts(self) -> None:
        """Prints the counts."""
        code, output = self.run_on({"a.go": DEFERRED, "b.go": DEFERRED + "\n" + DEFERRED})
        assert code == 0
        assert "a.go: 1 C.CString, 1 matching frees\n" in output
        assert "total: 3 C.CString, 3 matching frees\n" in output

    def test_fails_on_a_mismatch(self) -> None:
        """Fails on a mismatch."""
        code, output = self.run_on({"a.go": DEFERRED, "b.go": UNFREED})
        assert code == 1
        assert "total: 2 C.CString, 1 matching frees\n" in output
        assert "error: b.go:2: cPath is never freed\n" in output

    def test_fails_when_it_examined_nothing(self) -> None:
        """Fails when it examined nothing."""
        for files in ({}, {"a.go": "package spikard\n"}):
            code, output = self.run_on(files)
            assert code == 1
            assert "the check examined nothing" in output


if __name__ == "__main__":
    unittest.main()
