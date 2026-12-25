"""Tests for the check that the generated binding crates cannot panic."""

from __future__ import annotations

import contextlib
import io
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))

import check_binding_panics as gate  # noqa: E402

CLEAN = """//! Never calls `.unwrap()`.
fn message<'a>(value: &'a str) -> Option<char> {
    /* panic!("no") */
    log(".expect(", r#"unreachable!("raw")"#, '"', b'\\'');
    value.lock().unwrap_or_else(recover).chars().next()
}
"""

TEST_MODULE = """
#[cfg(test)]
mod tests {
    #[test]
    fn passes() {
        if true { value().unwrap(); }
    }
}
"""


class PanicsTest(unittest.TestCase):
    """Which calls count."""

    def test_comments_literals_and_test_items_do_not_count(self) -> None:
        """Text that names a panic is not a call."""
        assert gate.panics(CLEAN + TEST_MODULE) == []

    def test_code_after_a_test_item_counts(self) -> None:
        """Only the item under the attribute is skipped."""
        source = "#[cfg(test)]\nuse std::io;\nfn f() { g().unwrap() }\n"
        assert gate.panics(source) == [3]

    def test_every_form_is_found_on_its_line(self) -> None:
        """Each kind of panic is reported with its line."""
        forms = [
            ".unwrap()",
            ".unwrap_err()",
            '.expect("reason")',
            "panic!()",
            "::std::unreachable!()",
            "todo!()",
            "unimplemented!()",
        ]
        for form in forms:
            with self.subTest(form=form):
                assert gate.panics(f"{CLEAN}fn f() {{\n    value\n        {form};\n}}\n") == [9]

    def test_a_call_that_spans_lines_is_found(self) -> None:
        """The formatter may break a call chain."""
        assert gate.panics("fn f() {\n    lock\n        .lock()\n        .unwrap()\n}\n") == [4]


class MainTest(unittest.TestCase):
    """What the command reports."""

    def setUp(self) -> None:
        """Create an empty crate."""
        scratch = tempfile.TemporaryDirectory()
        self.addCleanup(scratch.cleanup)
        self.crate = Path(scratch.name)

    def write(self, name: str, content: str) -> None:
        """Write a file of the crate."""
        path = self.crate / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(content, encoding="utf-8")

    def run_gate(self) -> tuple[int, str, str]:
        """Return the status, the output and the errors of the command."""
        output, errors = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
            status = gate.main([str(self.crate)])
        return status, output.getvalue(), errors.getvalue()

    def test_a_clean_crate_passes_with_its_file_count(self) -> None:
        """The output says how much was examined."""
        self.write("lib.rs", CLEAN)
        assert self.run_gate() == (0, "1 files scanned, 0 calls that can panic\n", "")

    def test_one_added_unwrap_fails(self) -> None:
        """The check fires on one call."""
        self.write("lib.rs", f"{CLEAN}fn f() {{ g().unwrap() }}\n")
        status, output, errors = self.run_gate()
        assert status == 1
        assert "1 files scanned, 1 calls that can panic" in output
        assert errors == f"{self.crate / 'lib.rs'}:7: fn f() {{ g().unwrap() }}\n"

    def test_a_directory_without_rust_files_fails(self) -> None:
        """A scan of nothing is not a pass, and build output does not count."""
        self.write("target/debug/build.rs", "fn main() {}")
        status, _, errors = self.run_gate()
        assert status == 1
        assert "no Rust file to scan" in errors

    def test_only_a_compiled_service_file_is_scanned(self) -> None:
        """A file counts when `lib.rs` declares it."""
        self.write("lib.rs", '#[path = "service_configured.rs"]\npub mod service;\n')
        self.write("service.rs", "fn f() { g().unwrap() }")
        self.write("service_configured.rs", CLEAN)
        status, output, _ = self.run_gate()
        assert status == 0
        assert f"not compiled, skipped: {self.crate / 'service.rs'}\n" in output

        self.write("lib.rs", "pub mod service;\npub(crate) mod service_configured;\n")
        assert self.run_gate()[0] == 1

    def test_every_default_directory_exists(self) -> None:
        """A moved crate must not drop out of the check."""
        for source in gate.SOURCES:
            assert (ROOT / source).is_dir(), source


if __name__ == "__main__":
    unittest.main()
