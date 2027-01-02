"""Show that the evaluation counts what the model wrote, keeps the key to itself and refuses to report without a result.

No test calls the Claude API or needs the anthropic package: a stand-in with the same exceptions replaces it. Most tests
use a small tree whose example tests are a script. RepositoryTests read the real examples and the workflow.
"""

import contextlib
import io
import json
import os
import re
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest import mock

ROOT = Path(__file__).resolve().parents[3]
sys.path.insert(0, str(ROOT / "scripts/evals"))
import agent_eval  # noqa: E402
import eval_grade  # noqa: E402
import eval_model  # noqa: E402
import eval_tasks  # noqa: E402

KEY = "sk-ant-this-must-stay-secret"
DOCS = "# Spikard\n\nCall app.run() to start.\n"
WORKFLOW = ROOT / ".github/workflows/agent-eval.yaml"
TOPICS = ("auth", "error-handling", "hello-world", "streaming", "testing", "validation")
EXCLUDED = ("openapi",)
LANGUAGE_EXCLUDED = {"python": ("dependency-injection",)}
WORKS, BROKEN = "print('ok')\n", "print('broken')\n"

# Stands for examples/run_tests.py, with the names that the evaluation uses. ~keep
RUNNER = """
import json
from collections import Counter
from dataclasses import dataclass


class ExamplesError(Exception):
    pass


@dataclass
class Language:
    def count(self, output, report):
        if not report.is_file():
            raise ExamplesError("no report")
        return Counter(json.loads(report.read_text()))


LANGUAGES = {"python": Language()}


def expected_counts(examples, language):
    return json.loads((examples / "counts.json").read_text())
"""
# Stands for the test command: an example passes when its program prints the text of its expected.txt. ~keep
CHECK = """
import json, os, pathlib, subprocess, sys
project, report = map(pathlib.Path, sys.argv[1:])
assert (project / "support.txt").is_file()
print("environment:", sorted(os.environ))
passed = {}
for app in project.glob("*/app.py"):
    result = subprocess.run([sys.executable, app], capture_output=True, text=True)
    if result.stdout == (app.parent / "expected.txt").read_text():
        passed[app.parent.name] = 1
report.write_text(json.dumps(passed))
sys.exit(not passed)
"""


class APIStatusError(Exception):
    """The members of the SDK error that the evaluation reads."""

    def __init__(self, status_code, error_type, message="no"):
        """init  ."""
        super().__init__(message)
        self.status_code, self.type, self.message = status_code, error_type, message


class APIConnectionError(Exception):
    """A request that got no response."""

    message = "Connection error."


class FakeClient:
    """Answer each request with what `reply` returns for it, or raise it."""

    def __init__(self, reply):
        """init  ."""
        self.reply, self.requests = reply, []
        self.messages = SimpleNamespace(stream=self.stream)

    @contextlib.contextmanager
    def stream(self, **request):
        """Take the arguments of the SDK method and keep them. As in the SDK, a stream without a message asserts."""
        self.requests.append(request)
        reply = self.reply(request)
        if isinstance(reply, Exception):
            raise reply

        def get_final_message():
            assert reply is not None
            return reply

        yield SimpleNamespace(get_final_message=get_final_message)


def message(text, stop_reason="end_turn", model=eval_model.DEFAULT_MODEL):
    """A response with the members that the evaluation reads."""
    usage = SimpleNamespace(
        input_tokens=10, output_tokens=5, cache_read_input_tokens=None, cache_creation_input_tokens=100
    )
    thinking = SimpleNamespace(type="thinking", thinking="")
    content = [thinking, SimpleNamespace(type="text", text=text)]
    return SimpleNamespace(content=content, stop_reason=stop_reason, model=model, usage=usage)


def program(code):
    """An answer with one file."""
    return message(json.dumps({"files": [{"path": "app.py", "content": code}]}))


def has_docs(request):
    """Whether a request belongs to the arm with the documentation."""
    return DOCS in request["system"][0]["text"]


def docs_help(request):
    """A model that writes a working program only when it has the documentation."""
    return program(WORKS if has_docs(request) else BROKEN)


class EvalCase(unittest.TestCase):
    """A repository with one Python example per topic, whose program prints `ok`."""

    def setUp(self):
        """Write the tree and put the stand-ins in place."""
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.work = self.root / "work"
        self.write("examples/run_tests.py", RUNNER)
        self.write(
            "examples/counts.json", json.dumps(dict.fromkeys((*TOPICS, *EXCLUDED, *LANGUAGE_EXCLUDED["python"]), 1))
        )
        self.write("examples/python/support.txt", "")
        self.write("check.py", CHECK)
        self.write("llms-full.txt", DOCS)
        for topic in TOPICS:
            self.write(f"examples/python/{topic}/app.py", WORKS)
            self.write(f"examples/python/{topic}/expected.txt", "ok\n")
        command = (sys.executable, "{root}/check.py", "{project}", "{report}")
        self.patch(mock.patch.dict(eval_grade.COMMANDS, python=command))
        sdk = SimpleNamespace(APIStatusError=APIStatusError, APIConnectionError=APIConnectionError)
        self.patch(mock.patch.dict(sys.modules, anthropic=sdk))
        self.patch(mock.patch.dict("os.environ", {eval_model.KEY_VARIABLE: KEY, "GH_TOKEN": "gh-secret"}))

    def patch(self, patcher):
        """Start a patch until the end of the test."""
        patcher.start()
        self.addCleanup(patcher.stop)

    def write(self, name, text):
        """Write a file of the tree."""
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text, encoding="utf-8")

    def evaluate(self, reply=docs_help, *, command="run", options=("--repetitions", "2")):
        """Run the command line with a stand-in for the client. Returns the status and the output."""
        self.client = FakeClient(reply)
        self.patch(mock.patch.object(eval_model, "create_client", return_value=self.client))
        output = io.StringIO()
        argv = [command, "python", "--context", str(self.root / "llms-full.txt"), "--work", str(self.work), *options]
        with contextlib.redirect_stdout(output), contextlib.redirect_stderr(output):
            status = agent_eval.main(argv, self.root)
        return status, output.getvalue()

    def report(self):
        """Read the report of the last run."""
        return json.loads((self.work / "agent-eval-python.json").read_text(encoding="utf-8"))


class KeyTests(EvalCase):
    """The key is required, and it stays in the client."""

    def test_a_missing_or_empty_key_stops_the_run_and_names_the_variable(self):
        """A missing or empty key stops the run and names the variable."""
        for value in (None, "", " \n"):
            environ = {name: text for name, text in os.environ.items() if name != eval_model.KEY_VARIABLE}
            if value is not None:
                environ[eval_model.KEY_VARIABLE] = value
            output = io.StringIO()
            with (
                self.subTest(value=value),
                mock.patch.dict("os.environ", environ, clear=True),
                contextlib.redirect_stderr(output),
            ):
                assert agent_eval.main(["generate", "python"], self.root) == agent_eval.EXIT_NO_RESULT
                assert output.getvalue().startswith("error: ANTHROPIC_API_KEY is not set.")

    def test_the_client_gets_the_key_without_the_line_end_of_a_pasted_secret(self):
        """The client gets the key without the line end of a pasted secret."""
        with mock.patch.dict(sys.modules, anthropic=SimpleNamespace(Anthropic=lambda **options: options)):
            assert eval_model.create_client({eval_model.KEY_VARIABLE: f"{KEY}\n"})["api_key"] == KEY

    def test_grading_needs_no_key(self):
        """Grading needs no key."""
        assert self.evaluate(command="generate")[0] == 0
        with mock.patch.dict("os.environ"), mock.patch.object(eval_model, "create_client", side_effect=AssertionError):
            del os.environ[eval_model.KEY_VARIABLE]
            argv = ["grade", "python", "--context", str(self.root / "llms-full.txt"), "--work", str(self.work)]
            with contextlib.redirect_stdout(io.StringIO()):
                assert agent_eval.main(argv, self.root) == 0

    def test_no_secret_reaches_the_output_the_files_or_the_program(self):
        """No secret reaches the output the files or the program."""
        _, output = self.evaluate()
        written = [path.read_text(encoding="utf-8") for path in self.work.iterdir()]
        assert len(written) == 2
        for text in (output, *written, json.dumps(self.client.requests)):
            assert KEY not in text
        seen = next(attempt["output"] for attempt in self.report()["attempts"] if "output" in attempt)
        assert "'PATH'" in seen
        assert eval_model.KEY_VARIABLE not in seen
        assert "GH_TOKEN" not in seen


class RequestTests(EvalCase):
    """What the model gets, and how its response is read."""

    def test_the_arms_differ_only_in_the_documentation(self):
        """The arms differ only in the documentation."""
        self.evaluate(options=("--repetitions", "1"))
        requests = self.client.requests
        assert len(requests) == 2 * len(TOPICS)
        for docs, control in zip(requests[: len(TOPICS)], requests[len(TOPICS) :], strict=True):
            text = docs["system"][0].pop("text")
            assert DOCS in text
            assert control["system"][0].pop("text") == text.replace(DOCS, "")
            assert docs == control

    def test_a_request_names_the_model_and_the_files_and_sets_no_fallback(self):
        """A request names the model and the files and sets no fallback."""
        self.evaluate(options=("--repetitions", "1", "--model", "claude-test"), reply=lambda _: message("", "refusal"))
        request = self.client.requests[0]
        assert request["model"] == "claude-test"
        assert request["output_config"]["format"]["schema"]["properties"]["files"]["items"]["properties"]["path"] == {
            "type": "string",
            "enum": ["app.py"],
        }
        assert request.keys() == {"model", "max_tokens", "system", "messages", "output_config"}

    def test_only_exactly_the_files_of_the_task_are_an_answer(self):
        """Only exactly the files of the task are an answer."""
        task = eval_tasks.Task("typescript", "testing", ("app.ts", "handlers.ts"), "", 2)
        app, handlers = {"path": "app.ts", "content": "a"}, {"path": "handlers.ts", "content": "b"}
        assert eval_model.parse_files(json.dumps({"files": [handlers, app]}), task) == {
            "app.ts": "a",
            "handlers.ts": "b",
        }
        outside = {"path": "../support.ts", "content": ""}
        wrong = [[app], [app, app, handlers], [app, handlers, outside], [app, {**handlers, "content": 1}], [1], 1]
        for text in ["", "[]", "{}", *(json.dumps({"files": files}) for files in wrong)]:
            with self.subTest(text=text):
                assert eval_model.parse_files(text, task) is None

    def test_a_response_without_an_answer_is_an_attempt_that_did_not_pass(self):
        """A response without an answer is an attempt that did not pass."""
        reasons = {
            "max_tokens": "truncated",
            "model_context_window_exceeded": "truncated",
            "refusal": "refused",
            "schema_enforcement_failed": "invalid",
        }
        for stop_reason, outcome in reasons.items():
            with self.subTest(stop_reason=stop_reason):
                complete = json.dumps({"files": [{"path": "app.py", "content": WORKS}]})
                status, output = self.evaluate(lambda _, reason=stop_reason, text=complete: message(text, reason))
                assert status == agent_eval.EXIT_MISSED
                assert f"12 tasks attempted, 0 passed (0%); 12 {outcome}" in output

    def test_another_model_than_the_requested_one_is_no_result(self):
        """Another model than the requested one is no result."""
        status, output = self.evaluate(lambda _: message("", model="claude-other"))
        assert status == agent_eval.EXIT_NO_RESULT
        assert "claude-other answered" in output

    def test_a_model_whose_name_starts_with_the_requested_one_is_no_result(self):
        """A model whose name starts with the requested one is no result."""
        for served in ("claude-opus-5-6", "claude-opus-5-20260101-fast", "claude-opus-50"):
            with self.subTest(served=served):
                options = ("--repetitions", "1", "--model", "claude-opus-5")
                status, output = self.evaluate(
                    lambda request, model=served: message(docs_help(request).content[1].text, model=model),
                    options=options,
                )
                assert status == agent_eval.EXIT_NO_RESULT
                assert f"asked for the model claude-opus-5, but {served} answered" in output

    def test_a_dated_name_of_an_alias_is_the_requested_model(self):
        """A dated name of an alias is the requested model."""
        dated = f"{eval_model.DEFAULT_MODEL}-20260101"
        status, _ = self.evaluate(lambda request: message(docs_help(request).content[1].text, model=dated))
        assert status == 0


class ResultTests(EvalCase):
    """The counts, the control and the cases without a result."""

    def test_the_counts_come_from_the_tests(self):
        """The counts come from the tests."""

        def reply(request):
            broken = len(self.client.requests) == 1
            return program(BROKEN) if broken else docs_help(request)

        status, output = self.evaluate(reply)
        assert status == 0, output
        assert "with llms-full.txt: 12 tasks attempted, 11 passed (92%)" in output
        assert "with an empty context: 12 tasks attempted, 0 passed (0%)" in output
        assert "| auth | 1 of 2 | 0 of 2 | no |" in output
        report = self.report()
        assert report["arms"]["docs"]["usage"]["input_tokens"] == 120
        assert report["arms"]["docs"]["usage"]["cache_read_input_tokens"] == 0
        assert (report["model"], report["effort"]) == (eval_model.DEFAULT_MODEL, eval_model.EFFORT)
        assert (report["meets_threshold"], report["control_is_lower"], report["complete"]) == (True, True, True)

    def test_a_control_that_is_not_lower_fails(self):
        """A control that is not lower fails."""
        status, output = self.evaluate(lambda _: program(WORKS))
        assert status == agent_eval.EXIT_MISSED
        assert "The threshold of 80% is met." in output
        assert "The control did not pass fewer tasks" in output

    def test_a_missed_threshold_fails(self):
        """A missed threshold fails."""

        def reply(request):
            return docs_help(request) if len(self.client.requests) <= 7 else program(BROKEN)

        status, output = self.evaluate(reply)
        assert status == agent_eval.EXIT_MISSED
        assert "12 tasks attempted, 7 passed (58%)" in output
        assert "The threshold of 80% is missed." in output

    def test_a_failed_request_is_no_attempt_and_leaves_no_result(self):
        """A failed request is no attempt and leaves no result."""
        errors = [
            APIStatusError(429, "rate_limit_error"),
            APIStatusError(529, "overloaded_error"),
            APIStatusError(200, "overloaded_error"),
            APIConnectionError(),
        ]
        for error in errors:

            def reply(request, error=error):
                return error if len(self.client.requests) == 1 else docs_help(request)

            with self.subTest(error=error):
                status, output = self.evaluate(reply)
                assert status == agent_eval.EXIT_NO_RESULT
                assert "11 tasks attempted, 11 passed (no pass rate); 1 error" in output
                assert self.report()["meets_threshold"] is False
                assert self.evaluate(reply, command="generate")[0] == agent_eval.EXIT_NO_RESULT

    def test_a_response_that_ends_too_early_is_no_attempt(self):
        """A response that ends too early is no attempt."""
        for name, cut in (("no message", None), ("no stop reason", message('{"files": [', stop_reason=None))):

            def reply(request, cut=cut):
                return cut if len(self.client.requests) == 1 else docs_help(request)

            with self.subTest(name):
                status, output = self.evaluate(reply)
                assert status == agent_eval.EXIT_NO_RESULT
                assert "11 tasks attempted, 11 passed (no pass rate); 1 error" in output
                first = self.report()["attempts"][0]
                assert (first["outcome"], first["reason"]) == ("error", eval_model.CUT_OFF)

    def test_a_rejected_request_stops_at_once(self):
        """A rejected request stops at once."""
        for code, name in ((401, "authentication_error"), (404, "not_found_error"), (400, "invalid_request_error")):
            with self.subTest(code=code):
                status, output = self.evaluate(lambda _, code=code, name=name: APIStatusError(code, name))
                assert status == agent_eval.EXIT_NO_RESULT
                assert f"status {code}, {name}" in output
                assert len(self.client.requests) == 1

    def test_an_example_that_fails_its_own_tests_costs_no_request(self):
        """An example that fails its own tests costs no request."""
        self.write("examples/python/testing/app.py", BROKEN)
        status, output = self.evaluate()
        assert status == agent_eval.EXIT_NO_RESULT
        assert "the python example testing fails its own tests" in output
        assert not self.client.requests

    def test_a_program_that_is_in_the_documentation_is_marked(self):
        """A program that is in the documentation is marked."""
        self.write("examples/python/auth/app.py", f"# region: app\n{WORKS}# endregion\n")
        self.write("llms-full.txt", f"{DOCS}\n    print('ok')\n")
        self.evaluate(lambda _: program(WORKS))
        assert self.report()["program_in_context"]["auth"] is True

    def test_a_program_is_marked_only_when_the_documentation_has_every_file(self):
        """A program is marked only when the documentation has every file."""
        app, handlers = "start(add)\n", "export const add = 1\n"
        self.write("examples/typescript/testing/app.ts", f"// region: app\n{app}// endregion\n")
        self.write("examples/typescript/testing/handlers.ts", f"// region: handlers\n{handlers}// endregion\n")
        task = eval_tasks.Task("typescript", "testing", ("app.ts", "handlers.ts"), "", 2)
        for context, expected in ((app, False), (handlers, False), (f"{handlers}\nText.\n\n{app}", True)):
            with self.subTest(context=context):
                assert agent_eval.in_context(self.root, task, context) is expected

    def test_an_empty_or_missing_context_is_no_result(self):
        """An empty or missing context is no result."""
        self.write("llms-full.txt", "\n")
        assert self.evaluate()[0] == agent_eval.EXIT_NO_RESULT
        (self.root / "llms-full.txt").unlink()
        status, output = self.evaluate()
        assert status == agent_eval.EXIT_NO_RESULT
        assert "docs:build" in output
        assert not self.client.requests


class GradeTests(EvalCase):
    """Samples and examples that do not belong together, and a program that does not stop."""

    def test_samples_of_another_context_or_with_a_gap_are_rejected(self):
        """Samples of another context or with a gap are rejected."""
        self.evaluate(command="generate")
        path = agent_eval.samples_path(self.work, "python")
        saved = json.loads(path.read_text(encoding="utf-8"))
        path.write_text(json.dumps({**saved, "samples": saved["samples"][1:]}), encoding="utf-8")
        status, output = self.evaluate(command="grade")
        assert status == agent_eval.EXIT_NO_RESULT
        assert "expected 24 samples" in output
        path.write_text(json.dumps(saved), encoding="utf-8")
        self.write("llms-full.txt", f"{DOCS}More.")
        assert "made with another context file" in self.evaluate(command="grade")[1]

    def test_an_example_without_a_task_is_an_error(self):
        """An example without a task is an error."""
        topics = (*TOPICS, *EXCLUDED, *LANGUAGE_EXCLUDED["python"], "sse")
        self.write("examples/counts.json", json.dumps(dict.fromkeys(topics, 1)))
        status, output = self.evaluate()
        assert status == agent_eval.EXIT_NO_RESULT
        assert "do not have the same topics: sse\n" in output

    def test_an_excluded_topic_without_an_example_is_an_error(self):
        """An excluded topic without an example is an error."""
        self.write("examples/counts.json", json.dumps(dict.fromkeys((*TOPICS, *LANGUAGE_EXCLUDED["python"]), 1)))
        status, output = self.evaluate()
        assert status == agent_eval.EXIT_NO_RESULT
        assert "excludes topics that are no python example: openapi" in output

    def test_a_program_that_does_not_stop_fails(self):
        """A program that does not stop fails."""
        task = next(task for task in eval_tasks.load_tasks(self.root, "python") if task.topic == "hello-world")
        result = eval_grade.grade(self.root, task, {"app.py": "import time\ntime.sleep(60)\n"}, timeout=1)
        assert (result.passed, result.tests_passed) == (False, 0)
        assert "stopped after 1 seconds" in result.output


class RepositoryTests(unittest.TestCase):
    """The tasks fit the real examples, and the workflow keeps the key away from the programs."""

    def test_every_tier_1_example_has_a_task_or_is_excluded(self):
        """Every Tier 1 example has a task or is excluded."""
        for language in eval_tasks.LANGUAGES:
            with self.subTest(language=language):
                tasks = eval_tasks.load_tasks(ROOT, language)
                assert [task.topic for task in tasks] == list(TOPICS)
                examples = eval_tasks.example_runner(ROOT).expected_counts(ROOT / eval_tasks.EXAMPLES, language)
                assert examples.keys() - TOPICS == set(EXCLUDED) | set(LANGUAGE_EXCLUDED.get(language, ()))
                assert language in eval_grade.COMMANDS
                assert language in eval_tasks.example_runner(ROOT).LANGUAGES
                for task in tasks:
                    assert all(f"`{name}`" in task.prompt for name in task.files)

    def test_no_pull_request_starts_the_workflow(self):
        """No pull request starts the workflow."""
        text = WORKFLOW.read_text(encoding="utf-8")
        triggers = text[text.index("\non:") : text.index("\npermissions:")]
        assert "workflow_dispatch:" in triggers
        for trigger in ("pull_request", "push", "schedule", "workflow_run"):
            assert trigger not in triggers

    def workflow_jobs(self):
        """The text before the jobs, and the text of each job."""
        before, _, text = WORKFLOW.read_text(encoding="utf-8").partition("\njobs:\n")
        parts = re.split(r"^  (\w+):\n", text, flags=re.MULTILINE)
        jobs = dict(zip(parts[1::2], parts[2::2], strict=True))
        assert list(jobs) == ["docs", "generate", "grade"]
        return before, jobs

    def test_the_job_that_runs_the_programs_gets_no_secret(self):
        """The job that runs the programs gets no secret, and the two others give the key to one step each."""
        before, jobs = self.workflow_jobs()
        key = re.compile(r"^          ANTHROPIC_API_KEY: \$\{\{ secrets\.ANTHROPIC_API_KEY \}\}$", re.MULTILINE)
        assert not re.search(r"\bsecrets\b", before + jobs["grade"])
        for name, step in (("docs", "Require the API key"), ("generate", "Ask the model")):
            with self.subTest(job=name):
                steps = [part for part in jobs[name].split("\n      - ") if re.search(r"\bsecrets\b", part)]
                assert len(steps) == 1
                assert steps[0].startswith(f"name: {step}\n")
                assert len(key.findall(steps[0])) == len(re.findall(r"\bsecrets\b", steps[0])) == 1
        assert jobs["docs"].index("secrets.") < jobs["docs"].index("actions/checkout@")

    def test_the_job_that_runs_the_programs_saves_no_cache_after_them(self):
        """The job that runs the programs saves no cache after them, and exports no cache token."""
        grade = self.workflow_jobs()[1]["grade"]
        rust = next(part for part in grade.split("\n      - ") if "/setup-rust@" in part)
        assert 'disable-cache: "true"' in rust
        assert 'use-sccache: "false"' in rust
        for action in ("/setup-python-env@", "actions/cache", "sccache-action@"):
            assert action not in grade


if __name__ == "__main__":
    unittest.main()
