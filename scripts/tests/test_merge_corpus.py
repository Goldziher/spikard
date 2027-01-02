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
SPEC = importlib.util.spec_from_file_location("merge_corpus", ROOT / "scripts/corpus/merge.py")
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


class MergeCorpusCase(unittest.TestCase):
    """Create a small repository to convert."""

    def setUp(self) -> None:
        """Create a repository with both trees."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        subprocess.run(["git", "init", "--quiet", str(self.root)], check=True)  # noqa: S607
        self.write("fixtures/json_bodies.json", [fixture("field_missing", "json_bodies", "/items", 422)])
        self.write("fixtures/schema.json", {})
        self.write("testing_data/json_bodies/01_missing.json", old_case("Field missing", "/items", 422))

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


class TwinTests(MergeCorpusCase):
    """Match the cases that are in both trees."""

    def test_should_prefer_the_fixture_of_the_same_category(self) -> None:
        """Two categories have a case with one name, and the ids are numbered in the order of the files."""
        first, second = fixture("patch", "http_methods", "/items/1"), fixture("patch_2", "json_bodies", "/items/1")
        first["http"]["request"]["body"], second["http"]["request"]["body"] = {"price": 80}, {"price": 45}
        self.write("fixtures/http_methods.json", [first])
        self.write("fixtures/json_bodies.json", [fixture("field_missing", "json_bodies", "/items", 422), second])
        for source, price in (("http_methods/06_patch.json", 80), ("json_bodies/24_patch.json", 45)):
            case = old_case("Patch", "/items/1")
            case["request"]["body"] = {"price": price}
            self.write(f"testing_data/{source}", case)
        merge = merge_corpus.plan(self.root)
        assert merge.twins["http_methods/06_patch.json"] == ("http_methods", "patch")
        assert merge.twins["json_bodies/24_patch.json"] == ("json_bodies", "patch_2")

    def test_should_prefer_the_fixture_with_the_same_body(self) -> None:
        """The number after an id says nothing about the order of the old files."""
        entries = [fixture("patch", "json_bodies", "/items/1"), fixture("patch_2", "json_bodies", "/items/1")]
        entries[0]["http"]["request"]["body"], entries[1]["http"]["request"]["body"] = {"price": 80}, {"price": 45}
        self.write("fixtures/json_bodies.json", [fixture("field_missing", "json_bodies", "/items", 422), *entries])
        case = old_case("Patch", "/items/1")
        case["request"]["body"] = {"price": 45}
        self.write("testing_data/json_bodies/24_patch.json", case)
        assert merge_corpus.plan(self.root).twins["json_bodies/24_patch.json"] == ("json_bodies", "patch_2")

    def test_should_convert_a_case_whose_twin_is_taken(self) -> None:
        """A fixture stands for one case at most."""
        self.write("testing_data/edge_cases/01_missing.json", old_case("Field missing", "/items", 422))
        status, output, _ = self.merge("--apply")
        assert status == 0
        (kept,) = self.read("fixtures/pending/_edge_cases.json")
        assert kept["id"] == "edge_cases_field_missing"
        assert "| edge_cases | 0 | 0 | 1 | 0 | 0 | 0 | 1 |" in output

    def test_should_notice_two_cases_that_share_a_fixture(self) -> None:
        """The number of placed cases is right in that situation, so it needs its own check."""
        merge = merge_corpus.plan(self.root)
        merge.before["cors", "testing_data"] += 1
        merge.targets["cors/01_missing.json"] = merge.targets["json_bodies/01_missing.json"]
        assert merge_corpus.lost_cases(merge, merge.fixtures, merge.pending) == [
            "json_bodies/field_missing stands for more than one case: cors/01_missing.json, json_bodies/01_missing.json"
        ]

    def test_should_keep_what_only_the_old_case_states(self) -> None:
        """An assertion or a precondition is not dropped with the case."""
        active = fixture("cleanup", "di", "/items") | {"features": ["dependency_injection"]}
        active["behaviour"] = {"kind": "read_dependency", "keys": ["db"]}
        self.write("fixtures/di.json", [active])
        case = old_case("Cleanup", "/items", background={"expected_state": ["opened", "closed"]}, notes="In reverse")
        case["handler"]["dependencies"] = {"db": {"cleanup": True}}
        case["expected_response"]["cookies"] = {"session": {"max_age": 0}}
        self.write("testing_data/di/10_cleanup.json", case)
        status, output, _ = self.merge("--apply")
        assert status == 0
        assert self.read("fixtures/di.json") == [active]
        (kept,) = self.read("fixtures/pending/_di.json")
        assert kept["id"] == "di_cleanup"
        assert kept["pending"] == (
            "fixtures/di.json has the active version, `cleanup`, which lacks or contradicts what this case states in: "
            "background, expected_response.cookies, handler.dependencies."
        )
        assert kept["behaviour"] == active["behaviour"]
        assert kept["features"] == ["dependency_injection"]
        assert kept["background"] == {"expected_state": ["opened", "closed"]}
        assert kept["http"]["handler"]["dependencies"] == {"db": {"cleanup": True}}
        assert kept["http"]["expected_response"]["cookies"] == {"session": {"max_age": 0}}
        assert kept["notes"] == "In reverse"
        assert "| di | 1 | 0 | 1 | 1 | 1 | 1 | 1 |" in output
        assert "2 old cases were in both trees: 1 dropped, 1 kept" in output

    def test_should_drop_a_case_that_differs_only_in_its_notation(self) -> None:
        """fixtures/ has encoded bodies, the query in the path and the CORS policy under `middleware`."""
        form, parts = "application/x-www-form-urlencoded", "multipart/form-data"
        policy = {"allowed_origins": ["https://example.com"]}
        encoded = (
            '--b\r\nContent-Disposition: form-data; name="f"; filename="a.txt"\r\nContent-Type: text/plain\r\n\r\n'
            'text\r\n--b\r\nContent-Disposition: form-data; name="tags"\r\n\r\nx\r\n--b--\r\n'
        )
        file = {"field_name": "f", "filename": "a.txt", "content": "text", "content_type": "text/plain"}
        pairs = [
            ("query", {}, {"query_params": {"a": "1"}}, {}, {"query_params": {"a": "1"}, "path": "/query?a=1"}),
            (
                "form",
                {"content_type": form},
                {"form_data": {"a": ["1", "2"], "b": ""}, "headers": {"Content-Type": form}},
                {},
                {"body": "a=1&a=2&b=", "headers": {"content-type": form}},
            ),
            (
                "parts",
                {"cors": policy},
                {"files": [file], "data": {"tags": ["x"]}, "content_type": parts},
                {"middleware": {"cors": policy}},
                {"body": encoded, "content_type": f"{parts}; boundary=b"},
            ),
        ]
        entries = []
        for name, handler, request, new_handler, new_request in pairs:
            case, entry = old_case(name, f"/{name}"), fixture(name, "edge_cases", f"/{name}")
            case["handler"] |= handler
            case["request"] |= request
            entry["http"]["handler"] |= new_handler
            entry["http"]["request"] |= new_request
            entries.append(entry)
            self.write(f"testing_data/edge_cases/{name}.json", case)
        self.write("fixtures/edge_cases.json", entries)
        merge = merge_corpus.plan(self.root)
        assert {source: lines for source, lines in merge.differences.items() if lines} == {}
        assert len(merge.twins) == 1 + len(pairs)
        assert merge.pending == {}

    def test_should_keep_an_upload_that_the_fixture_does_not_send(self) -> None:
        """A notation is only equal if the content is."""
        case = old_case("Upload", "/files")
        case["request"]["files"] = [{"field_name": "f", "filename": "a.png", "magic_bytes": "89504e47"}]
        self.write("testing_data/multipart/17_upload.json", case)
        self.write("fixtures/multipart.json", [fixture("upload", "multipart", "/files")])
        assert self.merge("--apply")[0] == 0
        (kept,) = self.read("fixtures/pending/_multipart.json")
        assert kept["http"]["request"]["files"] == case["request"]["files"]


class MergeCorpusTests(MergeCorpusCase):
    """Convert a small repository."""

    def test_should_drop_a_case_that_fixtures_already_has(self) -> None:
        """The case that stays is the one in fixtures/."""
        before = self.read("fixtures/json_bodies.json")
        status, output, _ = self.merge("--apply")
        assert status == 0
        assert self.read("fixtures/json_bodies.json") == before
        assert not (self.root / "testing_data").exists()
        assert not (self.root / "fixtures/pending").exists()
        assert "| json_bodies | 1 | 0 | 1 | 1 | 0 | 1 | 0 |" in output
        assert "| total | 1 | 0 | 1 | 1 | 0 | 1 | 0 |" in output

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
        assert "| url_encoded | 0 | 0 | 1 | 0 | 0 | 0 | 1 |" in output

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
        assert "| jsonrpc | 0 | 0 | 4 | 0 | 0 | 0 | 4 |" in output

    def test_should_move_spec_documents_and_delete_the_old_schemas(self) -> None:
        """A document keeps its name and its bytes."""
        self.write("testing_data/schemas/todo.yaml", "openapi: 3.1.0\n")
        self.write("testing_data/schemas/README.md", "Old")
        self.write("testing_data/bench/published/README.md", "Checklist")
        self.write("testing_data/json_bodies/schema.json", {})
        self.write("testing_data/scripts/loader.py", "")
        assert self.merge("--apply")[0] == 0
        assert (self.root / "specs/schemas/todo.yaml").read_text() == "openapi: 3.1.0\n"
        assert [path.name for path in (self.root / "specs/schemas").iterdir()] == ["todo.yaml"]
        assert (self.root / "specs/bench/published/README.md").read_text() == "Checklist"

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
        assert "| cors | 0 | 1 | 0 | 0 | 0 | 0 | 1 |" in output

    def test_should_add_cases_that_arrive_after_the_first_run(self) -> None:
        """A branch that is merged later may still have old files."""
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.merge("--apply")
        self.write("testing_data/cors/01_simple.json", old_case("Simple", "/items"))
        self.write("testing_data/cors/02_late.json", old_case("Late", "/items"))
        assert self.merge("--apply")[0] == 0
        assert [case["id"] for case in self.read("fixtures/pending/_cors.json")] == ["late", "simple"]

    def test_should_move_protobuf_documents_and_convert_their_cases(self) -> None:
        """The .proto files sit between the cases of the same directory."""
        self.write("testing_data/protobuf/schemas/map.proto", 'syntax = "proto3";\n')
        self.write("testing_data/protobuf/01_unary.json", {"name": "unary", "protobuf": {}})
        self.write("a.rs", 'read_dir("../../testing_data/protobuf/schemas");\n')
        assert self.merge("--apply")[0] == 0
        assert (self.root / "specs/protobuf/schemas/map.proto").read_text() == 'syntax = "proto3";\n'
        assert (self.root / "a.rs").read_text() == 'read_dir("../../specs/protobuf/schemas");\n'
        assert [case["category"] for case in self.read("fixtures/pending/_grpc.json")] == ["grpc"]

    def test_should_decode_a_chunk_of_bytes_as_utf_8(self) -> None:
        """A stream of the old format has the same content as the fixture that stays."""
        chunks = [{"type": "bytes", "base64": "woDCgQ=="}, {"type": "text", "value": "end\\n"}]
        stream = merge_corpus._stream({"streaming": {"content_type": "text/plain", "chunks": chunks}})  # noqa: SLF001
        assert stream["stream"]["content"] == "\x80\x81end\n"

    def test_should_move_multipart_limits_out_of_the_middleware(self) -> None:
        """The harness has no middleware of that name, so the schema would refuse the block."""
        case = old_case("Too large", "/items", 413)
        case["handler"]["middleware"] = {"multipart": {"max_part_size": 16}}
        self.write("testing_data/multipart/01_large.json", case)
        assert self.merge("--apply")[0] == 0
        (kept,) = self.read("fixtures/pending/_multipart.json")
        assert kept["http"]["handler"] == {
            "route": "/items",
            "method": "POST",
            "multipart": {"max_part_size": 16},
        }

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

    def test_should_delete_the_check_that_compared_the_trees(self) -> None:
        """There is nothing to compare afterwards."""
        self.write("scripts/ci/python/fixture_parity_check.py", "testing_data/\n")
        assert self.merge()[0] == 0
        assert (self.root / "scripts/ci/python/fixture_parity_check.py").exists()
        assert self.merge("--apply")[0] == 0
        assert not (self.root / "scripts/ci/python/fixture_parity_check.py").exists()

    def test_should_report_how_a_dropped_case_differs(self) -> None:
        """The report is the record for the pull request."""
        self.write("testing_data/json_bodies/01_missing.json", old_case("Field missing", "/items", 422, notes="Order"))
        report = self.root / "report.json"
        self.merge("--report", str(report))
        written = self.read("report.json")
        assert "notes" not in written["fields_not_compared"]
        entry = written["cases"]["json_bodies/01_missing.json"]
        assert entry == {
            "now": ["fixtures/json_bodies/field_missing"],
            "twin": "fixtures/json_bodies/field_missing",
            "differences": [],
            "differences_with_another_notation": ['/notes: only in testing_data/: "Order"'],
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
        self.write(
            "a.rs",
            'read_dir("../../testing_data/json_bodies");\n'
            'root.join("testing_data").join("schemas");\n'
            'let fixtures = testing_data().join("schemas");\n',
        )
        self.write("a.py", 'SCHEMAS = REPO_ROOT / "testing_data"\n')
        self.write("crates/spikard-cli/a.rs", '"testing_data/websockets/ping.json"\n')
        self.write("crates/spikard-cli/src/codegen/engine.rs", 'output.join("testing_data")\n')
        self.write("crates/spikard-cli/tests/b.rs", 'root.join("testing_data").join("schemas")\n')
        status, _, errors = self.merge("--apply")
        assert status == 1
        assert [line.strip().rpartition(": ")[0] for line in errors.splitlines() if line.startswith("  ")] == [
            "a.py:1",
            "a.rs:1",
            "a.rs:2",
            "crates/spikard-cli/tests/b.rs:1",
        ]


if __name__ == "__main__":
    unittest.main()
