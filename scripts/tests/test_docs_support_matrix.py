"""Show that the support matrix follows its sources, and that the tier check fails without the evidence a tier needs."""

import json
import subprocess
import sys
import unittest
from pathlib import Path
from types import SimpleNamespace

from test_docs_build import SUPPORT_PAGE, DocsTree

ROOT = Path(__file__).resolve().parents[2]
SCRIPT = ROOT / "scripts/ci/python/docs_support_matrix.py"
sys.path.insert(0, str(SCRIPT.parent))

import docs_facts  # noqa: E402
import docs_support_matrix  # noqa: E402
import docs_support_results  # noqa: E402

DEFINITION = "scripts/ci/python/docs_support_matrix.toml"
HEADER = "crates/spikard-ffi/include/spikard.h"
COMMIT = "0123456789abcdef0123456789abcdef01234567"
NOTHING_CHECKED = 2
CATEGORIES = {"cors": "cors", "pathparams": "path_params", "06corsmaxage": "cors"}


def case(name: str, body: str = "") -> str:
    """One case of a JUnit report."""
    return f'<testsuite><testcase classname="{name}" name="test_it">{body}</testcase></testsuite>'


class SupportMatrixTests(DocsTree):
    """Change one source of the matrix per case."""

    def matrix(self, *arguments: str) -> tuple[int, str]:
        """Run the script over the tree."""
        command = [sys.executable, str(SCRIPT), "--root", str(self.root), *arguments]
        result = subprocess.run(command, capture_output=True, text=True, check=False)  # noqa: S603
        return result.returncode, result.stdout + result.stderr

    def ran(self, language: str, xml: str, status: int = 0, problems: tuple[str, ...] = ()) -> None:
        """Leave the reports of one suite."""
        self.write(f"reports/{language}/reports/junit.xml", xml)
        self.write(f"reports/{language}/run.json", json.dumps({"status": status, "problems": problems}))

    def collect(self) -> None:
        """Write the results of the suites that ran."""
        reports = str(self.root / "reports")
        status, output = self.matrix("collect", "--reports", reports, "--commit", COMMIT, "--date", "2026-12-25")
        assert status == 0, output

    def row(self, variable: str, first: str) -> list[str]:
        """The cells after the first one of a row."""
        text = docs_support_matrix.variables(self.root)[f"support.{variable}"]
        found = [line for line in text.splitlines() if line.startswith((f"| {first} |", f"| [{first}]"))]
        assert len(found) == 1, text
        return [cell.strip() for cell in found[0].split(" | ")][1:]

    def pass_the_tiers(self) -> None:
        """Give every Tier 1 and Tier 2 binding of the tree what its tier needs."""
        self.write("crates/spikard-e2e-http/binding-gaps.json", '{"contract_suites": {}, "gaps": []}')
        self.append(DEFINITION, 'suite = "go"\n')
        self.append(HEADER, "int32_t spikard_app_post(Handle owner);\n")
        self.write("reports/go/output.log", "ok\n")
        self.write("reports/go/run.json", '{"status": 0, "problems": []}')
        self.ran("python", case("tests.test_cors"))
        self.ran("node", case("tests/cors.test.ts"))
        self.collect()

    def test_page_shows_every_source(self) -> None:
        """The rendered tables hold the exports, the results, the kind of each suite and the release data."""
        self.ran("python", case("tests.test_http_methods", "<failure/>"), status=1)
        self.ran("node", case("tests/cors.test.ts"))
        self.collect()
        assert self.row("exports.1", "Routing") == ["1, 2", "yes", "yes |"]
        assert self.row("exports.1", "Hooks") == ["none", "no", "no |"]
        assert self.row("exports.2", "Routing") == ["1, 2", "1 of 2 |"]
        assert self.row("tests.1", "http_methods")[1:] == ["2", "1 failed", "contract: pass |"]
        assert self.row("tests.1", "cors")[1:] == ["2", "pass (1 of 2)", "contract: pass |"]
        assert self.row("tests.1", "hooks")[1:] == ["1", "not tested", "contract: pass |"]
        assert self.row("tests.2", "cors")[1:] == ["2", "no suite |"]
        kinds = " ".join(self.row("tests.1", "**Kind of suite**"))
        assert "[real binding](https://github.com/Goldziher/spikard/tree/main/e2e/python)" in kinds
        assert "[contract](https://github.com/Goldziher/spikard/tree/main/e2e/node)" in kinds
        assert self.row("bindings", "Python") == [
            "1",
            "Python 3.11",
            "Linux, Linux (musl)",
            "PyPI: `spikard`",
            "guaranteed",
            "release |",
        ]
        assert self.row("bindings", "C FFI") == [
            "2",
            "none",
            "Linux",
            "crates.io: `spikard-ffi`",
            "none",
            "release tag, without a pre-release marker |",
        ]
        assert r"No API \| yet." in docs_support_matrix.variables(self.root)["support.gaps"]
        assert "[012345678]" in docs_support_matrix.variables(self.root)["support.source"]
        assert self.run_docs("check")[0] == 0

    def test_versions_a_binding_needs(self) -> None:
        """The row names the host versions too, and a JVM target follows the Java package when the build does."""
        facts = docs_facts.load(self.root)
        assert docs_support_matrix.runtime_cell("elixir", "Elixir", facts) == "Elixir 1.17, Erlang/OTP 25"
        assert docs_support_matrix.runtime_cell("swift", "Swift", facts) == "Swift 6.2, macOS 26, iOS 16"
        assert docs_support_matrix.runtime_cell("kotlin", "JVM", facts) == "JVM 21"
        assert docs_support_matrix.runtime_cell("ffi", "none", facts) == "none"
        self.replace("packages/kotlin/build.gradle.kts", "JvmTarget.JVM_21", "JvmTarget.fromTarget(jdkBaseline)")
        assert docs_support_matrix.runtime_cell("kotlin", "JVM", docs_facts.load(self.root)) == "JVM 25"

    def test_published_version_follows_the_release_rule(self) -> None:
        """Tier 1 publishes the release, and a lower tier a pre-release unless its registry reads the release tag."""
        tagged = docs_facts.tag_versioned(self.root)
        versions = [docs_support_matrix.published_version(key, tier, tagged) for key, tier in (("go", 2), ("dart", 3))]
        assert versions == ["pre-release", "pre-release"]
        assert docs_support_matrix.published_version("php", 1, tagged) == "release"
        assert "without a pre-release marker" in docs_support_matrix.published_version("php", 2, tagged)

    def mutate(self, **statuses: str) -> None:
        """Leave a report of the mutation check for the suite of one binding."""
        entries = [{"language": "python", "category": name, "status": status} for name, status in statuses.items()]
        report = {"commit": COMMIT, "date": "2026-12-24", "rows": entries}
        self.write(docs_support_matrix.MUTATION, json.dumps(report))

    def test_mutation_check_is_shown(self) -> None:
        """The page lists the verdicts for the real suites, and calls no category a pass whose tests prove nothing."""
        self.ran("python", case("tests.test_cors"))
        self.collect()
        values = docs_support_matrix.variables(self.root)
        assert values["support.mutation"] == "This build has no results of the mutation check."
        assert self.row("tests.1", "cors")[2] == "pass (1 of 2)"

        self.mutate(cors="turned red", http_methods="still green")
        assert self.row("tests.1", "cors")[2] == "pass (1 of 2)"
        assert self.row("tests.1", "http_methods")[2] == "passes without the feature"
        assert self.row("mutation", "`cors`") == ["turned red |"]
        assert self.row("mutation", "`hooks`") == ["no result |"]
        text = docs_support_matrix.variables(self.root)["support.mutation"]
        assert "[012345678]" in text
        assert "of 2026-12-24" in text
        assert self.run_docs("check")[0] == 0

    def test_a_category_that_proves_nothing_does_not_carry_a_tier(self) -> None:
        """The tier check passes with a category that turned red, and fails with one that stayed green."""
        self.pass_the_tiers()
        self.mutate(cors="turned red", http_methods="not applicable")
        status, output = self.matrix("check")
        assert status == 0, output
        self.mutate(cors="still green", http_methods="not applicable")
        status, output = self.matrix("check")
        assert status == 1, output
        assert "Python (Tier 1): CORS: cors has no green result (passes without the feature)" in output

    def test_a_wrong_mutation_report_fails(self) -> None:
        """An empty report, another file and an unknown verdict are not read as a report without problems."""
        cases = (
            ('{"commit": "a", "date": "b", "rows": []}', "lists no category"),
            ("[]", "is not a report of mutation_check.py"),
            (
                '{"commit": "a", "date": "b", "rows": [{"language": "go", "category": "cors", "status": "ok"}]}',
                "unknown status ok",
            ),
        )
        for content, message in cases:
            with self.subTest(message=message):
                self.write(docs_support_matrix.MUTATION, content)
                status, output = self.matrix("check")
                assert status == 1, output
                assert message in output, output

    def test_page_without_results_says_so(self) -> None:
        """A build without test results shows no green cell."""
        values = docs_support_matrix.variables(self.root)
        assert "This build has no test results." in values["support.source"]
        assert "no result" in values["support.tests.1"]
        assert "pass" not in values["support.tests.1"]

    def test_removed_export_changes_the_matrix(self) -> None:
        """An exclusion in alef.toml removes the member from the reference page, and so from the matrix."""
        assert self.row("exports.1", "CORS") == ["1", "yes", "yes |"]
        self.replace("docs/reference/api-python.md", "###### cors()\n", "")
        assert self.row("exports.1", "CORS") == ["1", "1 of 2", "yes |"]

    def test_complete_evidence_passes(self) -> None:
        """The tier check passes and says how much it examined."""
        self.pass_the_tiers()
        status, output = self.matrix("check")
        assert status == 0, output
        assert "examined 10 cells of 3 Tier 1 and Tier 2 bindings, 0 problems" in output

    def test_missing_evidence_fails(self) -> None:
        """A missing export, a contract suite, a red category, an incomplete run and a missing run each fail."""
        gaps = "crates/spikard-e2e-http/binding-gaps.json"
        red = case("tests.test_cors", "<failure/>")
        cases = (
            (HEADER, "int32_t spikard_app_get(Handle owner);\n", "does not export App.post"),
            (gaps, '{"contract_suites": {"node": "mock"}, "gaps": []}', "cors has only a contract suite"),
            ("reports/python/reports/junit.xml", red, "Python (Tier 1): CORS: cors has no green result (1 failed)"),
            (
                "reports/python/run.json",
                '{"status": 0, "problems": ["too few"]}',
                "cors has no green result (no result",
            ),
            (
                "fixtures/skips.toml",
                '[[skip]]\ncategory = "cors"\nlanguages = ["go", "node"]\nhow = "omitted"\nreason = "No."\n',
                "(not tested)",
            ),
        )
        self.pass_the_tiers()
        for name, content, message in cases:
            with self.subTest(message=message):
                before = self.read(name)
                self.write(name, content)
                if content == red:
                    self.write("reports/python/run.json", '{"status": 1, "problems": []}')
                self.collect()
                status, output = self.matrix("check")
                assert status == 1, output
                assert message in output, output
                self.write(name, before)
                self.write("reports/python/run.json", '{"status": 0, "problems": []}')

    def test_the_skip_table_lists_the_entries_of_the_rust_suite(self) -> None:
        """Rust is no binding, and its skips still appear in the table."""
        matrix = SimpleNamespace(
            bindings=[],
            skips=[{"fixtures": ["a"], "languages": ["rust"], "how": "empty", "reason": "No."}],
        )
        table = docs_support_matrix.skips_table(matrix)
        assert "| `a` | Rust | passes without checking anything | No. |" in table

    def share_the_exports(self) -> None:
        """Let the C ABI of the tree borrow the suites of two bindings, and leave the result of the smoke test."""
        self.pass_the_tiers()
        self.replace(DEFINITION, 'suite = "go"\n', 'smoke = "ffi"\nsuites = ["python", "typescript"]\n')
        self.write("reports/ffi/output.log", "12 checks, 0 failures\n")
        self.write("reports/ffi/run.json", '{"status": 0, "problems": []}')
        self.collect()

    def test_the_c_abi_takes_its_result_from_the_smoke_test_and_the_shared_suites(self) -> None:
        """A green cell needs all three results, and the page says which tests stand for the missing suite."""
        self.share_the_exports()
        status, output = self.matrix("check")
        assert status == 0, output
        assert self.row("tests.2", "http_methods")[-1] == "pass |"
        kind = self.row("tests.2", "**Kind of suite**")[-1]
        assert "C smoke test, with the Python and TypeScript/Node suites" in kind

    def test_a_missing_result_fails_the_c_abi(self) -> None:
        """Without the smoke test or one of the two suites, or with a failed one, the check names the C ABI."""
        self.share_the_exports()
        smoke = "reports/ffi/run.json"
        cases = (
            ("reports/ffi", None, "cors_or_http (no result)"),
            ("reports/python", None, "cors_or_http (Python: no result)"),
            ("reports/node", None, "cors_or_http (TypeScript/Node: no result)"),
            (smoke, '{"status": 1, "problems": []}', "cors_or_http (smoke test failed)"),
            ("reports/ffi/output.log", "0 checks, 0 failures\n", "cors_or_http (smoke test failed)"),
        )
        for name, content, message in cases:
            with self.subTest(name=name, content=content):
                path = self.root / name
                if content is None:
                    path.rename(self.root / "removed")
                else:
                    before = self.read(name)
                    self.write(name, content)
                self.collect()
                status, output = self.matrix("check")
                assert status == 1, output
                expected = message.replace("cors_or_http", "http_methods has no green result")
                assert f"C FFI (Tier 2): Routing: {expected}" in output, output
                if content is None:
                    (self.root / "removed").rename(path)
                else:
                    self.write(name, before)

    def test_shared_suites_must_exist(self) -> None:
        """A name without a suite would make the evidence disappear without a word."""
        self.replace(DEFINITION, "[bindings.ffi]\n", '[bindings.ffi]\nsmoke = "ffi"\nsuites = ["ffi"]\n')
        status, output = self.matrix("check")
        assert status == 1, output
        assert "ffi needs `suites` that name bindings with a suite, not ffi" in output

    def test_no_results_is_an_error(self) -> None:
        """A tier check without a test result has checked nothing."""
        status, output = self.matrix("check")
        assert status == NOTHING_CHECKED, output
        assert "no test result was checked" in output
        status, output = self.matrix("collect", "--reports", str(self.root), "--commit", COMMIT, "--date", "today")
        assert status == 1, output
        assert "holds no e2e run" in output

    def test_wrong_definition_fails(self) -> None:
        """A new category, an unknown member, an App without members and an unlisted binding stop the build."""
        cases = (
            (DEFINITION, '"cors"]', "]", "fixture category cors belongs to 0 features"),
            (DEFINITION, "App.on_request", "App.on_typo", "neither a binding nor the core declares App.on_typo"),
            ("packages/python/spikard/app.py", "    def ", "    run ", "app.py: no member of App found"),
            (DEFINITION, "/app.d.ts", "/gone.d.ts", "typescript declares its App in none of"),
            (DEFINITION, "[bindings.ffi]", "[bindings.dart]", "do not both list dart, ffi"),
            ("platforms.toml", "[languages.ffi]", "[languages.other]", "`languages` has no ffi"),
        )
        for name, old, new, message in cases:
            with self.subTest(message=message):
                before = self.read(name)
                self.replace(name, old, new)
                status, output = self.run_docs("check")
                assert status == 1, output
                assert message in output, output
                self.write(name, before)

    def test_typed_table_fails(self) -> None:
        """A cell typed into the page, or a table left out of it, fails the docs check."""
        self.append(SUPPORT_PAGE, "\n| Python | yes |\n")
        self.assert_reported("holds a typed table row")
        self.replace(SUPPORT_PAGE, "\n| Python | yes |\n", "")
        self.replace(SUPPORT_PAGE, "{{ support.gaps }}", "")
        self.assert_reported("does not show support.gaps")


class ReportTests(DocsTree):
    """Read a failure from the report of each runner."""

    def test_each_runner(self) -> None:
        """Every reader finds the category of the failed test, and only that one."""
        trx = (
            '<TestRun xmlns="http://example.com/trx"><Results><UnitTestResult testName="E2e.CorsTests.X" '
            'outcome="Failed"/><UnitTestResult testName="E2e.PathParamsTests.Y" outcome="Passed"/></Results></TestRun>'
        )
        rspec = {
            "examples": [
                {"file_path": "./spec/cors_spec.rb", "status": "failed"},
                {"file_path": "./spec/path_params_spec.rb", "status": "passed"},
            ]
        }
        dart = "\n".join(
            json.dumps(event)
            for event in (
                {"type": "suite", "suite": {"id": 0, "path": "test/cors_test.dart"}},
                {"type": "testStart", "test": {"id": 1, "suiteID": 0}},
                {"type": "testDone", "testID": 1, "result": "failure"},
            )
        )
        cases = (
            ("python", "reports/a.xml", case("tests.test_cors", "<failure/>")),
            ("node", "reports/a.xml", case("tests/cors.test.ts", "<failure/>")),
            ("java", "reports/a.xml", case("dev.spikard.e2e.CorsTest", "<error/>")),
            ("csharp", "reports/a.trx", trx),
            ("ruby", "reports/a.json", json.dumps(rspec)),
            ("dart", "reports/a.json", dart),
            ("go", "output.log", "--- PASS: Test_01PathParams (0.01s)\n--- FAIL: Test_06CorsMaxAge (0.01s)\nFAIL\n"),
            ("elixir", "output.log", "  1) test cors_max_age caches it (E2e.CorsTest)\n     test/cors_test.exs:12\n"),
            ("swift", "output.log", "Test Case '-[SpikardE2ETests.CorsTests testMaxAge]' failed (0.1 seconds).\n"),
            ("zig", "output.log", "error: 'cors_test.test.cors_max_age' failed: expected 200\n"),
        )
        for language, name, content in cases:
            with self.subTest(language=language):
                self.write(f"reports/{language}/{name}", content)
                self.write(f"reports/{language}/run.json", '{"status": 1, "problems": []}')
                suite = docs_support_results.read_suite(self.root / "reports" / language, CATEGORIES)
                assert suite == {"complete": True, "problems": [], "failed": {"cors": 1}}

    def test_report_that_proves_nothing_is_incomplete(self) -> None:
        """A missing report, an unknown test and an exit status that the report does not explain are not a pass."""
        cases = (
            ("reports/other.txt", "", 0, "hold no *.xml file"),
            ("reports/a.xml", case("tests.test_cors"), 1, "the runner exited with 1, but its report has 0 failed"),
            ("reports/a.xml", case("tests.test_cors", "<failure/>"), 0, "the runner exited with 0"),
            ("reports/a.xml", case("tests.test_new", "<failure/>"), 1, "1 failed tests belong to no known category"),
        )
        for name, content, status, message in cases:
            with self.subTest(message=message):
                self.write(f"reports/python/{name}", content)
                self.write("reports/python/run.json", json.dumps({"status": status, "problems": []}))
                suite = docs_support_results.read_suite(self.root / "reports/python", CATEGORIES)
                assert not suite["complete"]
                assert any(message in problem for problem in suite["problems"]), suite


if __name__ == "__main__":
    unittest.main()
