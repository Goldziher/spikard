"""Tests for suite_counts.py."""

from __future__ import annotations

import json
import re
import shlex
import sys
import tomllib
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).parents[1]))

import suite_counts
from suite_counts import REPO_ROOT, Counts, CountError, SkipList

SKIPS = """
languages = ["python", "go", "rust"]
[fixtures]
auth = 3
[[skip]]
fixtures = ["01_token"]
languages = ["go"]
how = "skipped"
reason = "The client cannot send it."
[[skip]]
fixtures = ["basic"]
languages = ["go"]
how = "omitted"
reason = "There is no API."
[[extra]]
language = "python"
tests = ["test_stubs"]
reason = "It checks the stubs."
"""


@pytest.fixture
def root(tmp_path: Path) -> Path:
    """Build a repository with three fixtures and their Go tests."""
    fixtures = [
        {"id": "01_token", "category": "auth", "description": "A token"},
        {"id": "basic", "category": "auth", "description": "Basic", "skip": {"languages": ["go"], "reason": "x"}},
        {"id": "digest", "category": "auth", "description": "Digest"},
    ]
    (tmp_path / "fixtures").mkdir()
    (tmp_path / "fixtures/auth.json").write_text(json.dumps(fixtures))
    (tmp_path / "fixtures/schema.json").write_text("{}")
    (tmp_path / "fixtures/skips.toml").write_text(SKIPS)
    (tmp_path / "e2e/go").mkdir(parents=True)
    (tmp_path / "e2e/go/auth_test.go").write_text(
        'func Test_Token(t *testing.T) {\n\t// A token\n\tt.Skip("x")\n}\n\nfunc Test_Digest(t *testing.T) {\n}\n'
    )
    return tmp_path


def go_suite(*verdicts: str) -> list[str]:
    """Build a command that prints what `go test -v` prints."""
    lines = "\n".join(f"--- {verdict}: Test_{number} (0.00s)" for number, verdict in enumerate(verdicts))
    return [sys.executable, "-c", f"print({lines!r})"]


def edit_skips(root: Path, old: str, new: str) -> None:
    """Replace a piece of the skip list."""
    path = root / "fixtures/skips.toml"
    assert old in path.read_text()
    path.write_text(path.read_text().replace(old, new))


def test_expected_counts_come_from_fixtures_skips_and_extras(root: Path) -> None:
    skips = SkipList.load(root / "fixtures")

    assert skips.problems == []
    assert skips.expected("go") == Counts(collected=2, skipped=1)
    assert skips.expected("python") == Counts(collected=4, skipped=0)


def test_fixture_that_a_suite_skips_at_run_time_is_expected(root: Path) -> None:
    edit_skips(root, 'how = "omitted"', 'how = "skipped"')
    skips = SkipList.load(root / "fixtures")

    assert skips.problems == []
    assert skips.expected("go") == Counts(collected=3, skipped=2)


def test_matching_suite_passes(root: Path) -> None:
    assert suite_counts.run_suite("go", go_suite("PASS", "SKIP"), None, root) == 0


@pytest.mark.parametrize(
    ("verdicts", "message"),
    [
        ([], "no test verdicts"),
        (["SKIP"], "collected 1 test(s), expected 2"),
        (["PASS", "SKIP", "PASS"], "collected 3 test(s), expected 2"),
        (["SKIP", "SKIP"], "skipped 2 test(s), expected 1"),
        (["PASS", "PASS"], "skipped 0 test(s), expected 1"),
    ],
)
def test_wrong_count_fails_a_suite_that_passed(
    root: Path, capfd: pytest.CaptureFixture[str], verdicts: list[str], message: str
) -> None:
    assert suite_counts.run_suite("go", go_suite(*verdicts), None, root) == 1
    assert message in capfd.readouterr().err


def test_deleting_a_fixture_fails_even_when_the_suite_shrinks_with_it(
    root: Path, capfd: pytest.CaptureFixture[str]
) -> None:
    path = root / "fixtures/auth.json"
    path.write_text(json.dumps(json.loads(path.read_text())[:2]))

    assert suite_counts.run_suite("go", go_suite("SKIP"), None, root) == 1
    assert "category `auth` has 2 fixture(s), but skips.toml records 3" in capfd.readouterr().err


def test_status_of_a_failing_suite_is_kept(root: Path) -> None:
    assert suite_counts.run_suite("go", [sys.executable, "-c", "raise SystemExit(7)"], None, root) == 7


def test_missing_toolchain_fails(monkeypatch: pytest.MonkeyPatch, root: Path) -> None:
    with pytest.raises(CountError, match="`no-such-toolchain` is not installed"):
        suite_counts.run_suite("go", ["no-such-toolchain"], None, root)

    def missing(*_: object) -> int:
        raise CountError("missing")

    monkeypatch.setattr(suite_counts, "run_suite", missing)
    assert suite_counts.main(["run", "go", "--", "no-such-toolchain"]) == suite_counts.TOOLCHAIN_MISSING


def test_unlisted_inline_skip_fails(root: Path, capfd: pytest.CaptureFixture[str]) -> None:
    path = root / "e2e/go/auth_test.go"
    path.write_text(path.read_text() + "\n" * 9 + 'func Test_Other(t *testing.T) {\n\tt.Skip("x")\n}\n')

    assert suite_counts.run_suite("go", go_suite("PASS", "SKIP"), None, root) == 1
    assert "e2e/go/auth_test.go:18 has a skip that skips.toml does not list" in capfd.readouterr().err


def test_empty_rust_test_must_be_listed(root: Path) -> None:
    (root / "e2e/rust/tests").mkdir(parents=True)
    (root / "e2e/rust/tests/auth_test.rs").write_text("fn test_digest() {\n    // Unsupported: no callable API\n}\n")

    assert len(suite_counts.unlisted_markers("rust", root / "e2e", set())) == 1
    assert suite_counts.unlisted_markers("rust", root / "e2e", {"digest"}) == []


@pytest.mark.parametrize(
    ("old", "new", "problem"),
    [
        ('how = "omitted"', 'how = "empty"', "`basic` skips go, but skips.toml does not list it as omitted or skipped"),
        ('["basic"]', '["gone"]', "skips.toml lists fixture `gone`, which does not exist"),
        ('["basic"]', '["basic", "01_token"]', "skips.toml lists `01_token` twice for go"),
        ('"There is no API."', '" "', "skips.toml has an entry without a reason"),
        ('how = "omitted"', 'how = "ignored"', "`how` must be one of"),
        ('language = "python"', 'language = "perl"', "skips.toml names `perl`"),
        ('fixtures = ["basic"]', 'category = "none"', "category `none`, which has no fixtures"),
    ],
)
def test_contradictions_in_the_skip_list_are_reported(root: Path, old: str, new: str, problem: str) -> None:
    edit_skips(root, old, new)

    assert any(problem in found for found in SkipList.load(root / "fixtures").problems)


def test_a_skip_without_languages_applies_to_every_suite(root: Path) -> None:
    path = root / "fixtures/auth.json"
    path.write_text(path.read_text().replace('"languages": ["go"], ', ""))

    problems = SkipList.load(root / "fixtures").problems
    assert [problem.split(",")[0] for problem in problems] == [
        "fixture `basic` skips python",
        "fixture `basic` skips rust",
    ]


JUNIT = (
    '<testsuites><testsuite tests="3"><testcase name="a"/><testcase name="b"><skipped/></testcase>'
    '<testcase name="c"><failure/></testcase></testsuite></testsuites>'
)
TRX = (
    '<TestRun xmlns="http://microsoft.com/schemas/VisualStudio/TeamTest/2010"><Results>'
    '<UnitTestResult outcome="Passed"/><UnitTestResult outcome="NotExecuted"/><UnitTestResult outcome="Failed"/>'
    "</Results></TestRun>"
)
DART = "\n".join(
    json.dumps(event)
    for event in [
        {"type": "start"},
        {"type": "testDone", "hidden": True, "skipped": False},
        {"type": "testDone", "hidden": False, "skipped": True},
        {"type": "testDone", "hidden": False, "skipped": False},
        {"type": "testDone", "hidden": False, "skipped": False},
    ]
)
RSPEC = json.dumps({"summary": {"example_count": 3, "failure_count": 1, "pending_count": 1}})


@pytest.mark.parametrize(
    ("language", "name", "report"),
    [("python", "r.xml", JUNIT), ("csharp", "r.trx", TRX), ("ruby", "r.json", RSPEC), ("dart", "r.json", DART)],
)
def test_report_files(tmp_path: Path, language: str, name: str, report: str) -> None:
    reader = suite_counts.REPORT_READERS[language]
    with pytest.raises(CountError, match="wrote no"):
        reader(tmp_path)

    (tmp_path / name).write_text(report)
    assert reader(tmp_path) == [Counts(3, 1)]


def test_each_build_variant_is_a_run_of_its_own(tmp_path: Path) -> None:
    for variant in ("debug", "release"):
        (tmp_path / variant).mkdir()
        for number in range(2):
            (tmp_path / variant / f"{number}.xml").write_text(JUNIT)

    assert suite_counts.read_junit(tmp_path) == [Counts(6, 2), Counts(6, 2)]


@pytest.mark.parametrize(
    ("language", "output"),
    [
        (
            "rust",
            (
                "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out\n"
                "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out\n"
            ),
        ),
        (
            "go",
            "--- PASS: TestA (0.00s)\n    --- PASS: TestA/x (0.00s)\n--- SKIP: TestB (0.00s)\n--- FAIL: TestC (0s)\n",
        ),
        ("elixir", "Finished in 0.1 seconds\n3 tests, 1 failure, 1 skipped\n"),
        (
            "swift",
            (
                "\t Executed 1 test, with 0 failures (0 unexpected) in 0.1 seconds\n"
                "\t Executed 3 tests, with 1 test skipped and 0 failures (0 unexpected) in 0.1 seconds\n"
            ),
        ),
        ("zig", "Build Summary: 9/9 steps succeeded; 2/3 tests passed (1 skipped)\n"),
        ("zig", "Build Summary: 9/9 steps succeeded; 2/3 tests passed; 1 skipped\n"),
    ],
)
def test_runner_summaries(language: str, output: str) -> None:
    reader = suite_counts.OUTPUT_READERS[language]

    assert reader(output) == [Counts(3, 1)]
    with pytest.raises(CountError):
        reader("nothing ran\n")


def test_suites_without_skips_are_read() -> None:
    assert suite_counts.read_exunit("2 tests, 0 failures\n") == [Counts(2, 0)]
    assert suite_counts.read_xctest("Executed 2 tests, with 0 failures (0 unexpected)\n") == [Counts(2, 0)]
    assert suite_counts.read_zig("9/9 steps succeeded; 2/2 tests passed\n") == [Counts(2, 0)]


def test_stale_reports_are_deleted_before_the_run(root: Path) -> None:
    reports = root / "target"
    reports.mkdir()
    (reports / "old.xml").write_text(JUNIT)

    suite_counts.run_suite("go", go_suite("PASS", "SKIP"), reports, root)
    assert not (reports / "old.xml").exists()


def test_run_is_kept_for_the_support_matrix(monkeypatch: pytest.MonkeyPatch, root: Path) -> None:
    monkeypatch.setenv("E2E_REPORTS", str(root / "kept"))
    script = "import pathlib, sys; pathlib.Path(sys.argv[1], 'a.xml').write_text('<a/>'); print('--- FAIL: TestA (0s)')"
    suite_counts.run_suite("go", [sys.executable, "-c", script, "@REPORTS@"], None, root)
    result = json.loads((root / "kept/go/run.json").read_text(encoding="utf-8"))
    assert result["status"] == 0
    assert any("collected 1 test(s)" in problem for problem in result["problems"])
    assert "--- FAIL: TestA" in (root / "kept/go/output.log").read_text(encoding="utf-8")
    assert (root / "kept/go/reports/a.xml").is_file()


def test_repository_skip_list_is_consistent() -> None:
    assert SkipList.load(REPO_ROOT / "fixtures").problems == []


def test_every_e2e_suite_in_alef_toml_is_counted() -> None:
    config = tomllib.loads((REPO_ROOT / "alef.toml").read_text())
    crate = config["crates"][0]
    suites = {language: test for language, test in crate["test"].items() if "e2e" in test}
    skips = SkipList.load(REPO_ROOT / "fixtures")

    assert set(suites) == set(skips.languages) == set(crate["e2e"]["languages"]) - {"brew"}
    for language, test in suites.items():
        words = shlex.split(re.sub(r"[;()&|]", " ", test["e2e"]))
        script = next(index for index, word in enumerate(words) if word.endswith("suite_counts.py"))
        assert words[script + 1 : script + 3] == ["run", language]
        assert "e2e_precondition" not in test, "alef skips a suite whose e2e_precondition fails"


def test_table_lists_every_entry() -> None:
    skips = SkipList.load(REPO_ROOT / "fixtures")
    table = suite_counts.render_table(skips)

    assert all(entry["reason"].replace("|", "\\|") in table for entry in skips.entries)
    assert all(f"| {language} | {skips.expected(language).collected} |" in table for language in skips.languages)
