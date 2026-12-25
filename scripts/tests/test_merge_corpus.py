"""Verify that the fixture merge loses no case and can run again."""

import contextlib
import importlib.util
import io
import json
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("merge_corpus", ROOT / "scripts/fixtures/merge_corpus.py")
assert SPEC is not None and SPEC.loader is not None
merge_corpus = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = merge_corpus
SPEC.loader.exec_module(merge_corpus)


def fixture(identifier: str, category: str, path: str, status: int = 200) -> dict:
    """Return a case in the format of fixtures/."""
    return {
        "id": identifier,
        "category": category,
        "description": identifier,
        "behaviour": {"kind": "fixed"},
        "http": {
            "handler": {"route": path, "method": "POST"},
            "request": {"method": "POST", "path": path},
            "expected_response": {"status_code": status},
        },
    }


def old_case(name: str, path: str, status: int = 200, **extra: object) -> dict:
    """Return a case in the format of testing_data/."""
    return {
        "name": name,
        "description": name,
        "source": {"framework": "spikard"},
        "handler": {"route": path, "method": "POST"},
        "request": {"method": "POST", "path": path},
        "expected_response": {"status_code": status},
        **extra,
    }


class MergeCorpusTests(unittest.TestCase):
    """Convert a small repository."""

    def setUp(self) -> None:
        """Create a repository with both trees."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        subprocess.run(["git", "init", "--quiet", str(self.root)], check=True)  # noqa: S607
        self.write("fixtures/json_bodies.json", [fixture("field_missing", "json_bodies", "/items", 422)])
        self.write("fixtures/schema.json", {})
        self.write("testing_data/json_bodies/01_missing.json", old_case("Field missing", "/items?a=1", 422))

    def write(self, name: str, value: object) -> None:
        """Write a file, as JSON unless it is text."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(value if isinstance(value, str) else json.dumps(value))

    def read(self, name: str) -> object:
        """Read a JSON file of the repository."""
        return json.loads((self.root / name).read_text())

    def merge(self, *arguments: str) -> tuple[int, str, str]:
        """Run the command. Return its exit status, stdout and stderr."""
        output, errors = io.StringIO(), io.StringIO()
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(errors):
            status = merge_corpus.main(["--root", str(self.root), *arguments])
        return status, output.getvalue(), errors.getvalue()

    def files(self) -> dict[str, bytes]:
        """Return every file of the repository."""
        return {
            str(path.relative_to(self.root)): path.read_bytes()
            for path in self.root.rglob("*")
            if path.is_file() and ".git" not in path.parts
        }

    def test_should_drop_a_case_that_fixtures_already_has(self) -> None:
        """The case that stays is the one in fixtures/."""
        before = self.read("fixtures/json_bodies.json")
        status, output, _ = self.merge("--apply")
        assert status == 0
        assert self.read("fixtures/json_bodies.json") == before
        assert not (self.root / "testing_data").exists()
        assert not (self.root / "fixtures/pending").exists()
        assert "| json_bodies | 1 | 0 | 1 | 1 | 1 | 0 |" in output
        assert "| total | 1 | 0 | 1 | 1 | 1 | 0 |" in output

    def test_should_keep_a_case_that_only_shares_its_name(self) -> None:
        """url_encoded and json_bodies have different cases with one name."""
        self.write("testing_data/url_encoded/02_missing.json", old_case("Field missing", "/login", 422, notes="A form"))
        status, output, _ = self.merge("--apply")
        assert status == 0
        (kept,) = self.read("fixtures/pending/_url_encoded.json")
        assert kept["id"] == "url_encoded_field_missing"
        assert kept["http"]["request"]["path"] == "/login"
        assert kept["notes"] == "A form"
        assert kept["behaviour"] == {"kind": "fixed", "status": 200, "body": {"handler": "reached"}}
        assert "| url_encoded | 0 | 0 | 1 | 0 | 0 | 1 |" in output

    def test_should_find_a_twin_with_a_number_after_its_id(self) -> None:
        """fixtures/ numbers an id that another category has taken."""
        self.write("fixtures/url_encoded.json", [fixture("field_missing_2", "url_encoded", "/login", 422)])
        self.write("testing_data/url_encoded/02_missing.json", old_case("Field missing", "/login", 422))
        assert self.merge("--apply")[0] == 0
        assert not (self.root / "fixtures/pending").exists()

    def test_should_derive_a_missing_handler_from_the_request(self) -> None:
        """Some old cases have no handler block."""
        case = old_case("Redirect", "/old?a=1", 301)
        del case["handler"]
        self.write("testing_data/status_codes/05_redirect.json", case)
        self.merge("--apply")
        (kept,) = self.read("fixtures/pending/_status_codes.json")
        assert kept["http"]["handler"] == {"route": "/old", "method": "POST"}
        assert kept["behaviour"] == {"kind": "fixed", "status": 301}
        assert "derived from the request" in kept["pending"]

    def test_should_count_every_case_of_a_file(self) -> None:
        """A JSON-RPC file has one case, a list or cases by name."""
        self.write(
            "testing_data/jsonrpc/user_getById.json", {"name": "user_getById", "description": "Get", "tags": ["a"]}
        )
        self.write("testing_data/jsonrpc/validation/fields.json", [{"name": "one"}, {"name": "two"}])
        self.write("testing_data/jsonrpc/errors/custom.json", {"conflict": {"request": {}}})
        status, output, _ = self.merge("--apply")
        assert status == 0
        kept = self.read("fixtures/pending/_jsonrpc.json")
        assert [case["id"] for case in kept] == [
            "jsonrpc_errors_custom_conflict",
            "jsonrpc_user_get_by_id",
            "jsonrpc_validation_fields_one",
            "jsonrpc_validation_fields_two",
        ]
        assert kept[0]["jsonrpc"] == {"name": "conflict", "request": {}}
        assert kept[1]["tags"] == ["a"]
        assert "| jsonrpc | 0 | 0 | 4 | 0 | 0 | 4 |" in output

    def test_should_move_spec_documents_and_delete_the_old_schemas(self) -> None:
        """A document keeps its name and its bytes."""
        self.write("testing_data/schemas/todo.yaml", "openapi: 3.1.0\n")
        self.write("testing_data/schemas/README.md", "Old")
        self.write("testing_data/json_bodies/schema.json", {})
        self.write("testing_data/scripts/loader.py", "")
        assert self.merge("--apply")[0] == 0
        assert (self.root / "specs/schemas/todo.yaml").read_text() == "openapi: 3.1.0\n"
        assert [path.name for path in (self.root / "specs/schemas").iterdir()] == ["todo.yaml"]

    def test_should_change_nothing_without_apply(self) -> None:
        """The dry run prints the same table."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.write("notes.md", "testing_data/schemas/todo.yaml\n")
        before = self.files()
        _, dry, _ = self.merge()
        assert self.files() == before
        _, applied, _ = self.merge("--apply")
        assert [line for line in dry.splitlines() if line.startswith("|")] == [
            line for line in applied.splitlines() if line.startswith("|")
        ]

    def test_should_change_nothing_when_it_runs_again(self) -> None:
        """The second run starts from the pending cases of the first one."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.merge("--apply")
        before = self.files()
        status, output, _ = self.merge("--apply")
        assert status == 0
        assert self.files() == before
        assert "| cors | 0 | 1 | 0 | 0 | 0 | 1 |" in output

    def test_should_add_cases_that_arrive_after_the_first_run(self) -> None:
        """A branch that is merged later may still have old files."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.merge("--apply")
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.write("testing_data/cors/02_late.json", old_case("Late", "/items"))
        assert self.merge("--apply")[0] == 0
        assert [case["id"] for case in self.read("fixtures/pending/_cors.json")] == ["late", "simple"]

    def test_should_stop_at_a_file_it_does_not_know(self) -> None:
        """A new directory needs a decision, not a silent deletion."""
        self.write("testing_data/mcp/tools.json", {"name": "tools"})
        status, _, errors = self.merge("--apply")
        assert status == 1
        assert "testing_data/mcp/tools.json" in errors
        assert (self.root / "testing_data/mcp/tools.json").exists()

    def test_should_stop_at_a_field_it_has_no_place_for(self) -> None:
        """Data of a case that is converted is never dropped."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items", streaming={"chunks": []}))
        status, _, errors = self.merge("--apply")
        assert status == 1
        assert "streaming" in errors

    def test_should_notice_a_lost_case(self) -> None:
        """The check compares the tree with the cases that were there before."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        merge = merge_corpus.plan(self.root)
        assert merge_corpus.lost_cases(merge, merge.fixtures, merge.pending) == []
        assert merge_corpus.lost_cases(merge, merge.fixtures, {}) == ["testing_data/cors/01_simple.json: cors/simple"]
        assert merge_corpus.lost_cases(merge, {}, merge.pending) == [
            "testing_data/json_bodies/01_missing.json: json_bodies/field_missing",
            "fixtures/ fixtures json_bodies: 1 cases before, 0 after",
        ]

    def test_should_report_how_a_dropped_case_differs(self) -> None:
        """The report is the record for the pull request."""
        self.write(
            "testing_data/json_bodies/01_missing.json", old_case("Field missing", "/items", 422, background={"key": 1})
        )
        report = self.root / "report.json"
        self.merge("--report", str(report))
        entry = self.read("report.json")["cases"]["json_bodies/01_missing.json"]
        assert entry == {
            "now": ["fixtures/json_bodies/field_missing"],
            "differs_from_the_fixture_kept": ['/background: only in testing_data/: {"key": 1}'],
        }

    def test_should_rewrite_references(self) -> None:
        """Documents, cases and helpers get their new path; generated files and history stay."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.write(
            "crates/a/tests/a.rs",
            'load_fixture("testing_data/json_bodies/01_missing.json");\r\n'
            'load_fixture("testing_data/cors/01_simple.json");\n'
            'root.join("../../testing_data/schemas").join(name);\n'
            'root.join("../../testing_data").join("sql_handlers");\n',
        )
        self.write("CHANGELOG.md", "testing_data/schemas/\n")
        self.write("plugin/skills/a.md", "testing_data/schemas/\n")
        self.write("plugin/.ai-rulez/a.md", "testing_data/schemas/\n")
        status, _, errors = self.merge("--apply")
        assert (status, errors) == (0, "")
        with (self.root / "crates/a/tests/a.rs").open(newline="") as file:
            assert file.read() == (
                'load_fixture("fixtures/json_bodies.json#field_missing");\r\n'
                'load_fixture("fixtures/pending/_cors.json#simple");\n'
                'root.join("../../specs/schemas").join(name);\n'
                'root.join("../../specs").join("sql_handlers");\n'
            )
        assert (self.root / "CHANGELOG.md").read_text() == "testing_data/schemas/\n"
        assert (self.root / "plugin/skills/a.md").read_text() == "testing_data/schemas/\n"
        assert (self.root / "plugin/.ai-rulez/a.md").read_text() == "specs/schemas/\n"

    def test_should_list_references_that_need_a_person(self) -> None:
        """The output directory of the CLI has the same name and is not a reference."""
        self.write("a.rs", 'read_dir("../../testing_data/json_bodies");\n')
        self.write("crates/spikard-cli/a.rs", 'default = "testing_data"; "testing_data/websockets/ping.json"\n')
        status, _, errors = self.merge("--apply")
        assert status == 1
        assert "a.rs:1: " in errors
        assert "crates/spikard-cli" not in errors


if __name__ == "__main__":
    unittest.main()
