"""Tests for the check of the observability page against the telemetry names."""

from __future__ import annotations

import io
import sys
import tempfile
import unittest
from contextlib import redirect_stderr, redirect_stdout
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts/ci/python"))

import docs_observability  # noqa: E402

SOURCE = """\
pub const OTHER: &str = "_OTHER";

spans! {
    REQUEST = "request", "One request";
}

fields! {
    METHOD = "method", "The method";
    ROUTE = "route", "The route";
}

metrics! {
    DURATION = "duration", "s", Histogram,
        [METHOD, ROUTE],
        "The time";
}
"""

PAGE = """\
## Spans

| Name | Fields |
| --- | --- |
| `request` | `method` |

## Fields

| Name | Holds |
| --- | --- |
| `method` | The method, or `_OTHER` |
| `route` | The route |

## Metrics

| Name | Kind | Unit | Labels |
| --- | --- | --- | --- |
| `duration` | histogram | `s` | `method`, `route` |

| Value | Stands for |
| --- | --- |
| `_OTHER` | Another method |
"""


def problems(source: str = SOURCE, page: str = PAGE) -> list[str]:
    """The differences between a module and a page."""
    return docs_observability.check(docs_observability.read_names(source), page)


class DocsObservabilityTests(unittest.TestCase):
    """Run the check on sample files with planted faults."""

    def test_accepts_a_complete_page(self) -> None:
        """A page with a row for every name passes."""
        assert problems() == []

    def test_rejects_a_missing_name_of_each_kind(self) -> None:
        """A new span, field, metric or value in the module fails until the page has it."""
        for old, new, expected in (
            ('"One request";', '"One request";\n    AUTH = "auth", "Auth";', "lacks `auth`"),
            ('"The route";', '"The route";\n    SIZE = "size", "Size";', "lacks `size`"),
            ('"The time";', '"The time";\n    COUNT = "count", "1", Counter, [ROUTE], "Count";', "lacks `count`"),
            ('"_OTHER";', '"_OTHER";\npub const NONE: &str = "_none";', "value `_none`"),
        ):
            with self.subTest(expected):
                assert any(expected in problem for problem in problems(SOURCE.replace(old, new)))

    def test_a_name_in_prose_does_not_count(self) -> None:
        """Only a table row documents a name."""
        page = PAGE.replace("| `route` | The route |\n", "") + "\nThe `route` field.\n"
        assert problems(page=page) == ["the Fields table lacks `route`"]

    def test_rejects_a_name_that_the_module_does_not_have(self) -> None:
        """A removed or renamed name must leave the page."""
        page = PAGE.replace("| `route` | The route |", "| `route` | The route |\n| `old` | Gone |")
        assert problems(page=page) == ["the Fields table has `old`, which the module does not declare"]

    def test_rejects_a_wrong_kind_unit_or_label(self) -> None:
        """A metric row states what the module states."""
        for old, new in (("histogram", "counter"), ("`s`", "`ms`"), ("`method`, `route` |\n\n", "`method` |\n\n")):
            with self.subTest(new):
                assert any("metric `duration` needs" in problem for problem in problems(page=PAGE.replace(old, new)))

    def test_rejects_an_unknown_field_of_a_span(self) -> None:
        """A span row names fields of the module only."""
        page = PAGE.replace("| `request` | `method` |", "| `request` | `verb` |")
        assert problems(page=page) == ["span `request` lists `verb`, which is no field"]

    def test_fails_when_a_declaration_is_not_read(self) -> None:
        """A name in a form that the patterns do not know must not pass unchecked."""
        source = SOURCE.replace('METHOD = "method", "The method";', 'METHOD = concat!("me", "thod"), "The method";')
        with pytest.raises(ValueError):
            docs_observability.read_names(source)

    def test_rejects_a_name_listed_twice(self) -> None:
        """A second row must not hide what the first one says."""
        page = PAGE.replace("| `request` | `method` |", "| `request` | `verb` |\n| `request` | `method` |")
        assert problems(page=page) == ["the Spans table has `request` twice"]

    def test_rejects_an_unknown_value_of_the_fixed_values_table(self) -> None:
        """A value that left the module must leave that table too."""
        page = PAGE + "\n## Fixed values\n\n| Value | Means |\n| --- | --- |\n| `_missing` | Nothing |\n"
        assert problems(page=page) == ["the Fixed values table has `_missing`, which the module does not declare"]

    def test_fails_when_a_string_constant_is_not_read(self) -> None:
        """A raw string is a form that the pattern does not know."""
        source = SOURCE + 'pub const NEW_VALUE: &str = r"_new";\n'
        with pytest.raises(ValueError):
            docs_observability.read_names(source)

    def test_fails_when_two_entries_share_a_line(self) -> None:
        """An entry after another on its line is not read, so the check does not pass."""
        source = SOURCE.replace('"One request";', '"One request"; AUTH = "auth", "Auth";')
        with pytest.raises(ValueError, match="spans! declares 2 names, and 1 were read"):
            problems(source)

    def test_hidden_text_documents_nothing(self) -> None:
        """A row in a comment or in a code fence is not on the page."""
        row = "| `route` | The route |"
        for hidden in (f"<!--\n{row}\n-->", f"```\n{row}\n```", f"````md\n```\n{row}\n````"):
            assert problems(page=PAGE.replace(row, hidden)) == ["the Fields table lacks `route`"]

    def test_a_fixed_value_row_may_sit_in_the_spans_table(self) -> None:
        """Its last cell is prose, not a list of fields."""
        page = PAGE.replace("| `request` | `method` |", "| `request` | `method` |\n| `_OTHER` | Used by `tracing` |")
        assert problems(page=page) == []

    def test_exit_status(self) -> None:
        """0 for agreement, 1 for a difference, 2 when there is nothing to read."""
        with tempfile.TemporaryDirectory() as directory, redirect_stdout(io.StringIO()), redirect_stderr(io.StringIO()):
            root = Path(directory)
            arguments = ["--root", directory]
            assert docs_observability.main(arguments) == docs_observability.EXIT_NOTHING_CHECKED
            for name, text in ((docs_observability.NAMES, SOURCE), (docs_observability.PAGE, PAGE)):
                (root / name).parent.mkdir(parents=True, exist_ok=True)
                (root / name).write_text(text, encoding="utf-8")
            assert docs_observability.main(arguments) == 0
            (root / docs_observability.PAGE).write_text("# Empty\n", encoding="utf-8")
            assert docs_observability.main(arguments) == 1


if __name__ == "__main__":
    unittest.main()
