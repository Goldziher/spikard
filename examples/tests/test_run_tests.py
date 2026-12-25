"""Tests of examples/run_tests.py: it must fail when an example was not tested."""

import sys
from collections import Counter
from pathlib import Path

import pytest

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

import run_tests

CARGO_OUTPUT = """\
     Running tests/examples.rs (target/debug/deps/examples-1234)
running 3 tests
test hello_world::greets ... ok
test auth::denies ... ok
test auth::allows ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.10s
"""
PASSING = '<testcase classname="examples.python.{}.tests.test_it" name="{}"/>'
SKIPPED = '<testcase classname="examples.python.{}.tests.test_it" name="{}"><skipped/></testcase>'


def write_table(examples, rows):
    (examples / "test-counts.toml").write_text(f"[rust]\n{rows}\n[python]\n{rows}\n", encoding="utf-8")


@pytest.fixture
def examples(tmp_path):
    root = tmp_path / "examples"
    for language, entry in (("rust", "main.rs"), ("python", "app.py")):
        for topic in ("auth", "hello-world"):
            folder = root / language / topic
            folder.mkdir(parents=True)
            (folder / entry).write_text("", encoding="utf-8")
            (folder / "README.md").write_text("", encoding="utf-8")
    write_table(root, "auth = 2\nhello-world = 1")
    return root


def check(language, examples, code):
    return run_tests.check(language, examples, [sys.executable, "-c", code, run_tests.REPORT])


def check_rust(examples, output=CARGO_OUTPUT, status=0):
    return check("rust", examples, f"print({output!r}); raise SystemExit({status})")


def check_python(examples, *cases):
    report = f"<testsuites><testsuite>{''.join(cases)}</testsuite></testsuites>"
    return check("python", examples, f"import sys, pathlib; pathlib.Path(sys.argv[1]).write_text({report!r})")


def test_expected_rust_counts_pass(examples, capsys):
    assert check_rust(examples) == 0
    assert "rust examples: 3 tests passed in 2 examples, expected 3" in capsys.readouterr().out


def test_expected_python_counts_pass(examples, capsys):
    cases = (PASSING.format("auth", "a"), PASSING.format("auth", "b"), PASSING.format("hello-world", "c"))
    assert check_python(examples, *cases) == 0
    assert "python examples: 3 tests passed in 2 examples, expected 3" in capsys.readouterr().out


def test_a_rust_run_that_collects_nothing_fails(examples, capsys):
    assert check_rust(examples, "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored") == 1
    assert "auth: 0 tests passed, expected 2" in capsys.readouterr().err


def test_a_python_run_that_collects_nothing_fails(examples, capsys):
    assert check_python(examples) == 1
    assert "auth: 0 tests passed, expected 2" in capsys.readouterr().err


def test_a_missing_report_fails(examples):
    with pytest.raises(run_tests.ExamplesError, match="no report"):
        check("python", examples, "")


def test_an_untested_example_fails(examples, capsys):
    assert check_rust(examples, CARGO_OUTPUT.replace("test hello_world::greets ... ok\n", "")) == 1
    assert "hello-world: 0 tests passed, expected 1" in capsys.readouterr().err


def test_ignored_rust_tests_do_not_count(examples, capsys):
    assert check_rust(examples, CARGO_OUTPUT.replace("auth::denies ... ok", "auth::denies ... ignored")) == 1
    assert "auth: 1 tests passed, expected 2" in capsys.readouterr().err


def test_skipped_python_tests_do_not_count(examples, capsys):
    cases = (SKIPPED.format("auth", "a"), PASSING.format("auth", "b"), PASSING.format("hello-world", "c"))
    assert check_python(examples, *cases) == 1
    assert "auth: 1 tests passed, expected 2" in capsys.readouterr().err


def test_more_tests_than_expected_fail(examples, capsys):
    assert check_rust(examples, CARGO_OUTPUT + "test auth::extra ... ok\n") == 1
    assert "auth: 3 tests passed, expected 2" in capsys.readouterr().err


def test_a_failing_command_fails(examples, capsys):
    assert check_rust(examples, status=101) == 1
    assert "the test command exited with 101" in capsys.readouterr().err


def test_an_example_missing_from_the_table_fails(examples, capsys):
    write_table(examples, "auth = 2")
    assert check_rust(examples) == 1
    assert "rust/hello-world is not in test-counts.toml" in capsys.readouterr().err


def test_a_table_entry_without_an_example_fails(examples, capsys):
    write_table(examples, "auth = 2\nhello-world = 1\nsse = 1")
    assert check_rust(examples) == 1
    assert "rust/sse has no main.rs" in capsys.readouterr().err


@pytest.mark.parametrize("rows", ["", "auth = 0", "auth = true"])
def test_an_empty_or_invalid_table_is_an_error(examples, rows):
    write_table(examples, rows)
    with pytest.raises(run_tests.ExamplesError):
        check_rust(examples)


def test_an_example_without_a_readme_fails(examples, capsys):
    (examples / "rust/auth/README.md").unlink()
    assert check_rust(examples) == 1
    assert "rust/auth has no README.md" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("language", "path", "source"),
    [
        ("rust", "rust/auth/main.rs", "use spikard_http::Server;"),
        ("rust", "rust/auth/main.rs", '#[path = "../../test_apps/rust/a.rs"]'),
        ("python", "python/auth/app.py", "from spikard._spikard import App"),
        ("python", "python/auth/app.py", "from spikard import _spikard"),
    ],
)
def test_an_import_that_is_not_public_fails(examples, language, path, source):
    (examples / path).write_text(f"\n{source}\n", encoding="utf-8")
    problems = run_tests.layout_problems(examples, language, run_tests.expected_counts(examples, language))
    assert len(problems) == 1
    assert problems[0].startswith(f"{path}:2 uses ")


def test_colours_and_other_lines_are_ignored():
    output = "test auth::a ... \x1b[32mok\x1b[0m\ntest auth::b ... FAILED\ntest unnamed ... ok\n"
    assert run_tests.count_cargo(output, Path()) == Counter({"auth": 1})


@pytest.mark.parametrize("language", sorted(run_tests.LANGUAGES))
def test_the_repository_layout_matches_its_table(language):
    expected = run_tests.expected_counts(run_tests.EXAMPLES, language)
    assert run_tests.layout_problems(run_tests.EXAMPLES, language, expected) == []
