#!/usr/bin/env python3
"""Measure whether a model that reads only llms-full.txt can write a working Spikard service.

Usage:
    agent_eval.py run LANGUAGE [--context FILE] [--model ID] [--repetitions N] [--work DIRECTORY]
    agent_eval.py generate LANGUAGE [the same options]
    agent_eval.py grade LANGUAGE [--context FILE] [--work DIRECTORY]

`generate` gives the model one task per example topic, first with the context file and then with an empty one, and saves
the programs in agent-eval-LANGUAGE.samples.json. The second pass is the control: it shows what the model knows without
the documentation. `grade` runs the tests of the examples against each program, prints the attempted and passed tasks,
and writes agent-eval-LANGUAGE.json. It needs no API key, and it runs code that a model wrote. `run` does both.

Exit status: 0 when enough attempts passed and the control passed fewer; 1 when one of the two does not hold; 2 when
there is no result, for example without an API key or after a failed request.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import sys
from collections import Counter
from pathlib import Path
from typing import TYPE_CHECKING, Any

import eval_grade
import eval_model
import eval_tasks
from eval_tasks import EvalError, Task

sys.path.insert(0, str(eval_tasks.REPO_ROOT / "scripts/ci/python"))
import docs_regions  # noqa: E402

if TYPE_CHECKING:
    from collections.abc import Mapping, Sequence

SCHEMA_VERSION = 1
DOCS, CONTROL = "docs", "control"
ARMS = {DOCS: "with llms-full.txt", CONTROL: "with an empty context"}
CONTEXT = Path("site/llms-full.txt")
WORK = Path("target/agent-eval")
REPETITIONS = 3
EXIT_MISSED = 1
EXIT_NO_RESULT = 2


def digest(text: str) -> str:
    """Identify a text in a report."""
    return hashlib.sha256(text.encode()).hexdigest()


def read_context(path: Path) -> str:
    """The documentation. An empty file would make both arms equal."""
    if not path.is_file():
        raise EvalError(f"{path} does not exist; `mise run docs:build` writes site/llms-full.txt")
    text = path.read_text(encoding="utf-8")
    if not text.strip():
        raise EvalError(f"{path} is empty")
    return text


def samples_path(work: Path, language: str) -> Path:
    """Where `generate` leaves the programs for `grade`."""
    return work / f"agent-eval-{language}.samples.json"


def write_json(path: Path, value: Mapping[str, Any]) -> None:
    """Write a file for the next step or for the release."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")


def generate(tasks: Sequence[Task], context: str, client: Any, model: str, repetitions: int) -> dict[str, Any]:
    """Ask for every program. The requests of an arm follow each other, so that they share the prompt cache."""
    language = tasks[0].language
    samples = []
    total = len(ARMS) * repetitions * len(tasks)
    for arm, text in ((DOCS, context), (CONTROL, "")):
        for repetition in range(1, repetitions + 1):
            for task in tasks:
                sample = eval_model.ask(client, model, text, task)
                samples.append({"arm": arm, "topic": task.topic, "repetition": repetition, **sample})
                print(f"[{len(samples)}/{total}] {language} {task.topic} {ARMS[arm]}: {sample['outcome']}", flush=True)
    return {
        "schema_version": SCHEMA_VERSION,
        "language": language,
        "model": model,
        "effort": eval_model.EFFORT,
        "repetitions": repetitions,
        "context_sha256": digest(context),
        "context_bytes": len(context.encode()),
        "tasks_sha256": digest(eval_tasks.TASKS.read_text(encoding="utf-8")),
        "samples": samples,
    }


def check_samples(saved: Mapping[str, Any], tasks: Sequence[Task], context: str) -> None:
    """Require one sample per task, arm and repetition, all made from the present tasks and context."""
    if saved.get("schema_version") != SCHEMA_VERSION or saved.get("language") != tasks[0].language:
        raise EvalError("the samples come from another version of this script or are for another language")
    if saved["context_sha256"] != digest(context):
        raise EvalError("the samples were made with another context file")
    if saved["tasks_sha256"] != digest(eval_tasks.TASKS.read_text(encoding="utf-8")):
        raise EvalError(f"{eval_tasks.TASKS.name} changed after the samples were made")
    expected = Counter(
        (arm, task.topic, repetition)
        for arm in ARMS
        for task in tasks
        for repetition in range(1, saved["repetitions"] + 1)
    )
    found = Counter((sample["arm"], sample["topic"], sample["repetition"]) for sample in saved["samples"])
    if not expected or found != expected:
        raise EvalError(f"expected {expected.total()} samples, one per task, arm and repetition; found {found.total()}")


def in_context(root: Path, task: Task, context: str) -> bool:
    """Whether the documentation has every file of the example program itself, so that copying it is enough."""

    def squeeze(text: str) -> str:
        return "\n".join(line.strip() for line in text.splitlines() if line.strip())

    def main_part(name: str, text: str) -> str:
        regions, _ = docs_regions.parse_regions(name, task.topic, task.language, text)
        return max((region.code for region in regions), key=len, default=text)

    documentation = squeeze(context)
    files = eval_tasks.reference_files(root, task)
    return all(squeeze(main_part(name, text)) in documentation for name, text in files.items())


def grade(root: Path, tasks: Sequence[Task], saved: Mapping[str, Any], context: str) -> dict[str, Any]:
    """Test every program and build the report."""
    check_samples(saved, tasks, context)
    by_topic = {task.topic: task for task in tasks}
    attempts = []
    for sample in saved["samples"]:
        attempt = {**sample, "passed": False}
        if sample["outcome"] == "answered":
            result = eval_grade.grade(root, by_topic[sample["topic"]], sample["files"])
            attempt |= {"passed": result.passed, "tests_passed": result.tests_passed}
            if not result.passed:
                attempt["output"] = result.output
        attempts.append(attempt)

    arms = {arm: summarize([attempt for attempt in attempts if attempt["arm"] == arm]) for arm in ARMS}
    threshold = eval_tasks.pass_threshold()
    complete = not any(arm["errors"] for arm in arms.values())
    return {
        **{name: value for name, value in saved.items() if name != "samples"},
        "complete": complete,
        "pass_threshold": threshold,
        "meets_threshold": complete and arms[DOCS]["pass_rate"] >= threshold,
        "control_is_lower": complete and arms[CONTROL]["pass_rate"] < arms[DOCS]["pass_rate"],
        "arms": arms,
        "program_in_context": {task.topic: in_context(root, task, context) for task in tasks},
        "attempts": attempts,
    }


def summarize(attempts: Sequence[Mapping[str, Any]]) -> dict[str, Any]:
    """Count one arm. A request that failed is no attempt, and an arm with one has no pass rate."""
    outcomes = Counter(attempt["outcome"] for attempt in attempts)
    errors = outcomes["error"]
    attempted = len(attempts) - errors
    passed = sum(attempt["passed"] for attempt in attempts)
    return {
        "attempted": attempted,
        "passed": passed,
        "errors": errors,
        "pass_rate": passed / attempted if attempted and not errors else None,
        "outcomes": dict(sorted(outcomes.items())),
        "topics": {
            topic: sum(attempt["passed"] for attempt in attempts if attempt["topic"] == topic)
            for topic in sorted({attempt["topic"] for attempt in attempts})
        },
        "usage": {
            name: sum(attempt.get("usage", {}).get(name, 0) for attempt in attempts) for name in eval_model.USAGE
        },
    }


def describe(report: Mapping[str, Any]) -> str:
    """The result in Markdown, for the terminal and for the summary of the workflow run."""
    lines = [f"## {report['language']}: {report['model']}, effort {report['effort']}", ""]
    for arm, label in ARMS.items():
        counts = report["arms"][arm]
        rate = "no pass rate" if counts["pass_rate"] is None else f"{counts['pass_rate']:.0%}"
        others = ", ".join(f"{number} {name}" for name, number in counts["outcomes"].items() if name != "answered")
        lines.append(
            f"- {label}: {counts['attempted']} tasks attempted, {counts['passed']} passed ({rate})"
            + (f"; {others}" if others else "")
        )
    lines += ["", "| Topic | With llms-full.txt | Control | Program is in llms-full.txt |", "| --- | --- | --- | --- |"]
    for topic, copied in report["program_in_context"].items():
        passed = [f"{report['arms'][arm]['topics'][topic]} of {report['repetitions']}" for arm in ARMS]
        lines.append(f"| {topic} | {passed[0]} | {passed[1]} | {'yes' if copied else 'no'} |")
    lines.append("")
    if not report["complete"]:
        lines.append("No result: a request failed, so generate the samples again.")
        return "\n".join(lines)
    met = "met" if report["meets_threshold"] else "missed"
    lines.append(f"The threshold of {report['pass_threshold']:.0%} is {met}.")
    if not report["control_is_lower"]:
        lines.append("The control did not pass fewer tasks, so this run does not show that the documentation helps.")
    return "\n".join(lines)


def exit_status(report: Mapping[str, Any]) -> int:
    """The status of a report, as the module docstring describes it."""
    if not report["complete"]:
        return EXIT_NO_RESULT
    return 0 if report["meets_threshold"] and report["control_is_lower"] else EXIT_MISSED


def positive(text: str) -> int:
    """Parse the number of repetitions."""
    number = int(text)
    if number < 1:
        raise argparse.ArgumentTypeError("must be at least 1")
    return number


def parse_arguments(argv: Sequence[str] | None) -> argparse.Namespace:
    """Read the command line."""
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", choices=("run", "generate", "grade"))
    parser.add_argument("language", choices=eval_tasks.LANGUAGES)
    parser.add_argument("--context", type=Path, default=eval_tasks.REPO_ROOT / CONTEXT, help="the text the model reads")
    parser.add_argument("--model", default=eval_model.DEFAULT_MODEL, help="a Claude model ID (default: %(default)s)")
    parser.add_argument("--repetitions", type=positive, default=REPETITIONS, help="attempts per task and arm")
    parser.add_argument("--work", type=Path, default=eval_tasks.REPO_ROOT / WORK, help="directory of the results")
    return parser.parse_args(argv)


def evaluate(arguments: argparse.Namespace, root: Path, environ: Mapping[str, str]) -> int:
    """Run one command."""
    # A missing key must not cost the time of anything else. ~keep
    client = eval_model.create_client(environ) if arguments.command != "grade" else None
    context = read_context(arguments.context)
    tasks = eval_tasks.load_tasks(root, arguments.language)
    path = samples_path(arguments.work, arguments.language)
    if arguments.command != "generate":
        # A package that is not built must not cost requests either. ~keep
        eval_grade.check_references(root, tasks)
    if client is not None:
        saved = generate(tasks, context, client, arguments.model, arguments.repetitions)
        write_json(path, saved)
        if arguments.command == "generate":
            if errors := [sample["reason"] for sample in saved["samples"] if sample["outcome"] == "error"]:
                raise EvalError(f"{len(errors)} requests failed, so there is no result. The first: {errors[0]}")
            return 0
    if not path.is_file():
        raise EvalError(f"{path} does not exist; `agent_eval.py generate {arguments.language}` writes it")
    report = grade(root, tasks, json.loads(path.read_text(encoding="utf-8")), context)
    write_json(arguments.work / f"agent-eval-{arguments.language}.json", report)
    print(describe(report))
    return exit_status(report)


def main(argv: Sequence[str] | None = None, root: Path = eval_tasks.REPO_ROOT) -> int:
    """Run the command line."""
    try:
        return evaluate(parse_arguments(argv), root, os.environ)
    except EvalError as error:
        print(f"error: {error}", file=sys.stderr)
        return EXIT_NO_RESULT


if __name__ == "__main__":
    sys.exit(main())
