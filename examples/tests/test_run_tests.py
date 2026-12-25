"""Tests of examples/run_tests.py: it must fail when an example was not tested."""

import json
import sys
import tomllib
import xml.etree.ElementTree as ET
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

ENTRY_POINTS = {name: language.entry_point for name, language in run_tests.LANGUAGES.items()}


def write_table(examples, rows):
    tables = "\n".join(f"[{language}]\n{rows}" for language in ENTRY_POINTS)
    (examples / "test-counts.toml").write_text(tables, encoding="utf-8")


@pytest.fixture
def examples(tmp_path):
    root = tmp_path / "examples"
    for language, entry in ENTRY_POINTS.items():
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


def check_report(language, examples, report):
    return check(language, examples, f"import sys, pathlib; pathlib.Path(sys.argv[1]).write_text({report!r})")


def check_python(examples, *cases):
    return check_report("python", examples, f"<testsuites><testsuite>{''.join(cases)}</testsuite></testsuites>")


def check_typescript(examples, *cases):
    tests = "".join(f'<testcase classname="{topic}/app.test.ts" name="a">{child}</testcase>' for topic, child in cases)
    return check_report("typescript", examples, f"<testsuites><testsuite>{tests}</testsuite></testsuites>")


def check_ruby(examples, *cases):
    tests = [{"file_path": f"./examples/ruby/{topic}/spec/a_spec.rb", "status": status} for topic, status in cases]
    return check_report("ruby", examples, json.dumps({"examples": tests}))


TEST_CLASS = {"auth": "AuthTest", "hello-world": "HelloWorldTest"}


def check_php(examples, *cases):
    tests = "".join(f'<testcase classname="Examples.{TEST_CLASS[topic]}">{child}</testcase>' for topic, child in cases)
    return check_report("php", examples, f"<testsuites><testsuite>{tests}</testsuite></testsuites>")


def check_elixir(examples, *topics):
    lines = [f"/a/examples/elixir/test/{topic.replace('-', '_')}_test.exs\n" for topic in topics]
    return check_report("elixir", examples, "".join(lines))


def check_go(examples, *cases):
    package = "github.com/Goldziher/spikard/examples/go"
    events = [{"Action": action, "Package": f"{package}/{topic}", "Test": test} for topic, test, action in cases]
    # Go also reports the end of each package, and compiler output is not JSON.
    events.append({"Action": "pass", "Package": f"{package}/auth"})
    lines = "\n".join(["# a compiler warning", *map(json.dumps, events)])
    return check("go", examples, f"print({lines!r})")


def check_java(examples, *cases):
    suites = [
        f'<testsuite><testcase classname="a.{TEST_CLASS[topic]}">{child}</testcase></testsuite>'
        for topic, child in cases
    ]
    return check(
        "java",
        examples,
        "import sys, pathlib; root = pathlib.Path(sys.argv[1]); root.mkdir()\n"
        f"for number, suite in enumerate({suites!r}): (root / f'TEST-{{number}}.xml').write_text(suite)",
    )


def check_csharp(examples, *cases):
    results = "".join(
        f'<UnitTestResult testName="Examples.Tests.{TEST_CLASS[topic]}s.A(b: 1.5)" outcome="{outcome}"/>'
        for topic, outcome in cases
    )
    namespace = "http://microsoft.com/schemas/VisualStudio/TeamTest/2010"
    report = f'<TestRun xmlns="{namespace}"><Results>{results}</Results></TestRun>'
    return check(
        "csharp",
        examples,
        "import sys, pathlib; root = pathlib.Path(sys.argv[1]); root.mkdir()\n"
        f"(root / 'report.trx').write_text({report!r})",
    )


PASSED = {
    check_php: [("auth", ""), ("auth", ""), ("hello-world", "")],
    check_elixir: ["auth", "auth", "hello-world"],
    check_go: [("auth", "TestA", "pass"), ("auth", "TestB", "pass"), ("hello-world", "TestA", "pass")],
    check_java: [("auth", ""), ("auth", ""), ("hello-world", "")],
    check_csharp: [("auth", "Passed"), ("auth", "Passed"), ("hello-world", "Passed")],
}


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


def test_expected_typescript_counts_pass(examples, capsys):
    assert check_typescript(examples, ("auth", ""), ("auth", ""), ("hello-world", "")) == 0
    assert "typescript examples: 3 tests passed in 2 examples, expected 3" in capsys.readouterr().out


def test_expected_ruby_counts_pass(examples, capsys):
    assert check_ruby(examples, ("auth", "passed"), ("auth", "passed"), ("hello-world", "passed")) == 0
    assert "ruby examples: 3 tests passed in 2 examples, expected 3" in capsys.readouterr().out


def test_the_tests_of_a_generated_project_count(examples):
    generated = '<testcase classname="{}" name="a"/>'
    report = "<testsuites><testsuite>{}</testsuite></testsuites>".format

    python = [generated.format(f"examples.python.{name}") for name in ("auth.tests.test_a", "auth.api.test_b")]
    python.append(PASSING.format("hello-world", "c"))
    assert check_report("python", examples, report("".join(python))) == 0

    names = ("auth/app.test.ts", "auth/api/operations.test.ts", "hello-world/app.test.ts")
    assert check_report("typescript", examples, report("".join(map(generated.format, names)))) == 0

    names = ("auth/spec/a_spec.rb", "auth/api/operations_spec.rb", "hello-world/spec/a_spec.rb")
    tests = [{"file_path": f"./examples/ruby/{name}", "status": "passed"} for name in names]
    assert check_report("ruby", examples, json.dumps({"examples": tests})) == 0


@pytest.mark.parametrize("check_language", PASSED)
def test_expected_counts_pass(examples, capsys, check_language):
    assert check_language(examples, *PASSED[check_language]) == 0
    assert "examples: 3 tests passed in 2 examples, expected 3" in capsys.readouterr().out


@pytest.mark.parametrize("check_language", [check_typescript, check_ruby, *PASSED])
def test_a_report_without_tests_fails(examples, capsys, check_language):
    assert check_language(examples) == 1
    assert "auth: 0 tests passed, expected 2" in capsys.readouterr().err


@pytest.mark.parametrize("child", ["<skipped/>", "<failure/>", "<error/>"])
def test_typescript_tests_that_did_not_pass_do_not_count(examples, capsys, child):
    assert check_typescript(examples, ("auth", child), ("auth", ""), ("hello-world", "")) == 1
    assert "auth: 1 tests passed, expected 2" in capsys.readouterr().err


@pytest.mark.parametrize("status", ["pending", "failed"])
def test_ruby_tests_that_did_not_pass_do_not_count(examples, capsys, status):
    assert check_ruby(examples, ("auth", status), ("auth", "passed"), ("hello-world", "passed")) == 1
    assert "auth: 1 tests passed, expected 2" in capsys.readouterr().err


@pytest.mark.parametrize(
    ("check_language", "case"),
    [
        *((check_php, ("auth", child)) for child in ("<skipped/>", "<failure/>", "<error/>")),
        *((check_java, ("auth", child)) for child in ("<skipped/>", "<failure/>", "<error/>")),
        *((check_csharp, ("auth", outcome)) for outcome in ("NotExecuted", "Failed")),
        *((check_go, ("auth", "TestB", action)) for action in ("skip", "fail")),
        (check_go, ("auth", "TestA/subtest", "pass")),
    ],
)
def test_other_results_do_not_count(examples, capsys, check_language, case):
    passed = PASSED[check_language]
    assert check_language(examples, case, *passed[1:]) == 1
    assert "auth: 1 tests passed, expected 2" in capsys.readouterr().err


@pytest.mark.parametrize("language", ["python", "typescript", "ruby", "php", "elixir", "csharp"])
def test_a_missing_report_fails(examples, language):
    with pytest.raises(run_tests.ExamplesError, match="no report"):
        check(language, examples, "")


def test_a_missing_directory_of_java_reports_fails(examples):
    with pytest.raises(run_tests.ExamplesError, match="no report"):
        check("java", examples, "")


def test_the_command_runs_in_the_directory_of_the_language(examples, capsys):
    check("elixir", examples, "import os, sys; print(os.getcwd()); open(sys.argv[1], 'w').close()")
    assert str(examples / "elixir") in capsys.readouterr().out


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


@pytest.mark.parametrize("files", [("main.py", "README.md"), ("main.py",), ("README.md",)])
def test_a_directory_without_the_entry_point_and_a_count_fails(examples, capsys, files):
    folder = examples / "python/validation"
    folder.mkdir()
    for file in files:
        (folder / file).write_text("", encoding="utf-8")
    cases = (PASSING.format("auth", "a"), PASSING.format("auth", "b"), PASSING.format("hello-world", "c"))
    assert check_python(examples, *cases) == 1
    errors = capsys.readouterr().err
    assert "python/validation is not in test-counts.toml" in errors
    assert "python/validation has no app.py" in errors


@pytest.mark.parametrize("name", [".pytest_cache", "__pycache__", "node_modules", "support", "test", "tests"])
def test_a_directory_without_examples_is_not_an_example(examples, name):
    (examples / "python" / name).mkdir()
    expected = run_tests.expected_counts(examples, "python")
    assert run_tests.layout_problems(examples, "python", expected) == []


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
        ("typescript", "typescript/auth/app.ts", 'import { App } from "@spikard/node/service";'),
        ("typescript", "typescript/auth/app.ts", 'import { App } from "../../../crates/spikard-node/index.mjs";'),
        ("ruby", "ruby/auth/app.rb", 'require "spikard/introspection"'),
        ("ruby", "ruby/auth/app.rb", "Spikard.app_run([])"),
        ("php", "php/auth/app.php", "app_run([], null);"),
        ("php", "php/auth/app.php", "require __DIR__ . '/../../../packages/php/src/App.php';"),
        ("elixir", "elixir/auth/app.exs", "Spikard.Native.app_run([])"),
        ("elixir", "elixir/auth/app.exs", "alias Spikard.{App, Native}"),
        ("go", "go/auth/main.go", 'import "github.com/Goldziher/spikard/packages/go/cmd/setup"'),
        ("java", "java/auth/Main.java", "import dev.spikard.NativeLib;"),
        ("csharp", "csharp/auth/Program.cs", '[DllImport("spikard_ffi")]'),
    ],
)
def test_an_import_that_is_not_public_fails(examples, language, path, source):
    (examples / path).write_text(f"\n{source}\n", encoding="utf-8")
    problems = run_tests.layout_problems(examples, language, run_tests.expected_counts(examples, language))
    assert len(problems) == 1
    assert problems[0].startswith(f"{path}:2 uses ")


def test_installed_packages_are_not_checked(examples):
    installed = examples / "typescript/node_modules/a/app.ts"
    installed.parent.mkdir(parents=True)
    installed.write_text('import "@spikard/node/service";', encoding="utf-8")
    expected = run_tests.expected_counts(examples, "typescript")
    assert run_tests.layout_problems(examples, "typescript", expected) == []


def test_colours_and_other_lines_are_ignored():
    output = "test auth::a ... \x1b[32mok\x1b[0m\ntest auth::b ... FAILED\ntest unnamed ... ok\n"
    assert run_tests.count_cargo(output, Path()) == Counter({"auth": 1})


@pytest.mark.parametrize("language", sorted(run_tests.LANGUAGES))
def test_the_repository_layout_matches_its_table(language):
    expected = run_tests.expected_counts(run_tests.EXAMPLES, language)
    assert run_tests.layout_problems(run_tests.EXAMPLES, language, expected) == []


def test_the_java_examples_use_the_version_of_the_workspace():
    # `alef sync-versions` writes both. Another version would test a published package instead of this checkout.
    cargo = tomllib.loads((run_tests.EXAMPLES.parent / "Cargo.toml").read_text(encoding="utf-8"))
    pom = ET.parse(run_tests.EXAMPLES / "java/pom.xml")  # noqa: S314
    maven = {"m": "http://maven.apache.org/POM/4.0.0"}
    assert pom.findtext("m:properties/m:spikard.version", namespaces=maven) == cargo["workspace"]["package"]["version"]
