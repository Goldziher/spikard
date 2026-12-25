"""Verify that the fixture validation finds a broken case, and that it counts what it checked."""

import contextlib
import importlib.util
import io
import json
import shutil
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("validate_corpus", ROOT / "scripts/corpus/validate.py")
assert SPEC is not None and SPEC.loader is not None
validate_corpus = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = validate_corpus
SPEC.loader.exec_module(validate_corpus)


def http_case(identifier: str = "a_case", category: str = "sample") -> dict:
    """Return the smallest valid HTTP case."""
    return {
        "id": identifier,
        "category": category,
        "description": "A sample",
        "behaviour": {"kind": "fixed"},
        "http": {
            "handler": {"route": "/", "method": "GET"},
            "request": {"method": "GET", "path": "/"},
            "expected_response": {"status_code": 200},
        },
    }


def grpc_case() -> dict:
    """Return a case that only fixtures/pending/ may have."""
    return {
        "id": "grpc_case",
        "category": "grpc",
        "description": "A sample",
        "pending": "No suite can run it.",
        "grpc": {
            "name": "Sample",
            "protobuf": {},
            "handler": {"service": "a.B", "method": "C"},
            "request": {},
            "expected_response": {},
        },
    }


class ValidateCorpusTests(unittest.TestCase):
    """Check small trees with the schema of the repository."""

    def setUp(self) -> None:
        """Create a tree with one valid case."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.fixtures = self.root / "fixtures"
        self.fixtures.mkdir()
        shutil.copy(ROOT / "fixtures/schema.json", self.fixtures)
        self.write("sample.json", [http_case()])

    def write(self, name: str, value: object) -> None:
        """Write a file of the tree."""
        path = self.fixtures / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(json.dumps(value))

    def problems(self) -> list[str]:
        """Return what the validation says about the tree."""
        return validate_corpus.check_tree(self.fixtures)[1]

    def run_main(self) -> tuple[int, str]:
        """Run the command on the tree. Return its exit status and stdout."""
        output = io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(io.StringIO()):
            status = validate_corpus.main(self.root)
        return status, output.getvalue()

    def test_should_report_the_number_of_files_and_cases(self) -> None:
        """The count is what shows that the check looked at something."""
        self.write("pending/_grpc.json", [grpc_case()])
        self.write("other.json", [http_case("b", "other"), http_case("c", "other")])
        status, output = self.run_main()
        assert status == 0
        assert "validated 3 files with 4 cases, 0 problems" in output

    def test_should_fail_when_there_is_nothing_to_validate(self) -> None:
        """An empty tree is not a valid tree."""
        (self.fixtures / "sample.json").unlink()
        assert self.run_main()[0] == 1

    def test_should_find_a_case_that_breaks_the_schema(self) -> None:
        """The message names the file and the place."""
        case = http_case()
        case["http"]["expected_response"]["status_code"] = "200"
        self.write("sample.json", [case])
        found = self.problems()
        assert len(found) == 1
        assert found[0].startswith("sample.json[0].http.expected_response.status_code: ")

    def test_should_find_an_unknown_key(self) -> None:
        """alef ignores a key it does not know, so a wrong name would remove an assertion or a setting."""
        for path, key in (
            ((), "tag"),
            (("http",), "response"),
            (("http", "handler"), "schema"),
            (("http", "handler", "parameters"), "queries"),
            (("http", "request"), "params"),
            (("http", "expected_response"), "text"),
        ):
            with self.subTest(key=key):
                case = http_case()
                target = case
                for name in path:
                    target = target.setdefault(name, {})
                target[key] = {}
                self.write("sample.json", [case])
                found = self.problems()
                assert len(found) == 1
                assert f"'{key}' was unexpected" in found[0]

    def test_should_allow_keys_that_alef_ignores_only_in_a_pending_case(self) -> None:
        """An active case with such a key would look like it tests more than it does."""
        case = http_case("b")
        case["http"]["expected_response"]["cookies"] = {"session": {"max_age": 0}}
        self.write("pending/_sample.json", [case | {"pending": "No suite reads the cookies."}])
        assert self.problems() == []
        self.write("sample.json", [case | {"id": "c"}])
        found = self.problems()
        assert len(found) == 1
        assert found[0].startswith("sample.json[0].http.expected_response: 'cookies' ")

    def test_should_require_exactly_one_kind_of_case(self) -> None:
        """A case without a payload tests nothing."""
        case = http_case()
        del case["http"], case["behaviour"]
        self.write("sample.json", [case])
        assert len(self.problems()) == 1

    def test_should_find_an_id_that_is_used_twice(self) -> None:
        """Generated tests are named after the id."""
        self.write("other.json", [http_case("a_case", "other")])
        assert self.problems() == ["sample.json: `a_case` is also in other.json"]

    def test_should_find_a_case_in_the_file_of_another_category(self) -> None:
        """The file name and the category must agree."""
        self.write("sample.json", [http_case(category="other")])
        assert self.problems() == ["sample.json: `a_case` has category `other`"]

    def test_should_keep_pending_cases_out_of_the_generated_ones(self) -> None:
        """A pending case that alef reads, or a pending file without a reason, is an error."""
        self.write("grpc.json", [grpc_case()])
        self.write("pending/_sample.json", [http_case("b")])
        assert self.problems() == [
            "grpc.json: `grpc_case` must not have `pending`",
            "pending/_sample.json: `b` needs `pending`",
        ]

    def test_should_find_files_that_alef_would_read_or_skip_by_mistake(self) -> None:
        """alef reads every .json file whose name does not start with `_`."""
        self.write("pending/grpc.json", [grpc_case()])
        self.write("_other.json", [http_case("b", "other")])
        self.write("deep/other.json", [http_case("c", "other")])
        assert [problem.partition(":")[0] for problem in self.problems()] == [
            "_other.json",
            "deep/other.json",
            "pending/grpc.json",
        ]

    def test_should_fail_while_a_second_tree_exists(self) -> None:
        """Merging a branch must not bring the old tree back."""
        (self.root / "testing_data").mkdir()
        assert self.run_main()[0] == 1

    def test_should_accept_the_fixtures_of_the_repository(self) -> None:
        """The schema fits the real tree."""
        counts, found = validate_corpus.check_tree(ROOT / "fixtures")
        assert found == []
        assert counts["auth.json"] > 0


if __name__ == "__main__":
    unittest.main()
