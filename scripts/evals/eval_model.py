"""Ask Claude for the program of a task, with one context file and nothing else."""

from __future__ import annotations

import json
import re
from typing import TYPE_CHECKING, Any

from eval_tasks import EvalError, Task

if TYPE_CHECKING:
    from collections.abc import Mapping

KEY_VARIABLE = "ANTHROPIC_API_KEY"
DEFAULT_MODEL = "claude-opus-5-6"
EFFORT = "medium"
MAX_TOKENS = 64_000
TIMEOUT_SECONDS = 1200.0
MAX_RETRIES = 5
HTTP_TOO_MANY_REQUESTS = 429
HTTP_SERVER_ERROR = 500
# The types of an error that a stream reports after it started with status 200. ~keep
TRANSIENT_TYPES = frozenset({"api_error", "overloaded_error", "rate_limit_error", "timeout_error"})
CUT_OFF = "the response ended before it was complete"
USAGE = ("input_tokens", "output_tokens", "cache_read_input_tokens", "cache_creation_input_tokens")
# What a response without a complete answer counts as. Any other stop reason has no answer either. ~keep
WITHOUT_ANSWER = {
    "max_tokens": "truncated",
    "model_context_window_exceeded": "truncated",
    "refusal": "refused",
}

INSTRUCTIONS = """\
You write small web services with Spikard, a web toolkit that has packages for several languages. The text between the \
documentation tags is the only documentation of Spikard you have. You cannot run code, open links or ask questions. If \
the documentation does not cover something, write the program that is most likely to work.

An automated test starts the program and checks its responses, so follow the names, status codes and bodies in the task \
exactly."""


def read_key(environ: Mapping[str, str]) -> str:
    """The API key from the environment. GitHub Actions sets an empty value for a secret that does not exist."""
    key = environ.get(KEY_VARIABLE, "").strip()
    if not key:
        raise EvalError(
            f"{KEY_VARIABLE} is not set. Export a Claude API key, or add it to the repository as the secret "
            f"{KEY_VARIABLE} for the workflow"
        )
    return key


def create_client(environ: Mapping[str, str]) -> Any:
    """The client of the official SDK. It retries a transient failure itself."""
    key = read_key(environ)
    try:
        import anthropic  # noqa: PLC0415
    except ImportError as error:
        raise EvalError(
            "the anthropic package is not installed; run the script with uv, as scripts/evals/README.md shows"
        ) from error
    return anthropic.Anthropic(api_key=key, timeout=TIMEOUT_SECONDS, max_retries=MAX_RETRIES)


def build_request(model: str, context: str, task: Task) -> dict[str, Any]:
    """The arguments of one request. The two arms of the evaluation differ only in `context`.

    The documentation comes first and is marked for the prompt cache, so the tasks of an arm share it. There is no
    fallback model: an answer of another model would not measure the one in the report.
    """
    file = {
        "type": "object",
        "properties": {"path": {"type": "string", "enum": list(task.files)}, "content": {"type": "string"}},
        "required": ["path", "content"],
        "additionalProperties": False,
    }
    schema = {
        "type": "object",
        "properties": {"files": {"type": "array", "items": file}},
        "required": ["files"],
        "additionalProperties": False,
    }
    return {
        "model": model,
        "max_tokens": MAX_TOKENS,
        "system": [
            {
                "type": "text",
                "text": f"{INSTRUCTIONS}\n\n<documentation>\n{context}\n</documentation>",
                "cache_control": {"type": "ephemeral"},
            }
        ],
        "messages": [{"role": "user", "content": task.prompt}],
        "output_config": {"effort": EFFORT, "format": {"type": "json_schema", "schema": schema}},
    }


def parse_files(text: str, task: Task) -> dict[str, str] | None:
    """The files of an answer, or None when they are not exactly the files of the task."""
    try:
        files = json.loads(text)["files"]
        found = {file["path"]: file["content"] for file in files}
    except (json.JSONDecodeError, KeyError, TypeError):
        return None
    if len(found) != len(files) or found.keys() != set(task.files):
        return None
    return found if all(isinstance(content, str) for content in found.values()) else None


def ask(client: Any, model: str, context: str, task: Task) -> dict[str, Any]:
    """Send one request. The outcome is answered, invalid, refused, truncated or error.

    An error is a failure of the service, so it says nothing about the documentation. A failure that every request would
    repeat, such as a rejected key, raises EvalError.
    """
    import anthropic  # noqa: PLC0415

    try:
        with client.messages.stream(**build_request(model, context, task)) as stream:
            message = stream.get_final_message()
    except anthropic.APIStatusError as error:
        # The message of the service names the cause and never repeats the key. ~keep
        reason = f"status {error.status_code}, {error.type or 'no type'}: {error.message}"
        transient = error.status_code == HTTP_TOO_MANY_REQUESTS or error.status_code >= HTTP_SERVER_ERROR
        if transient or error.type in TRANSIENT_TYPES:
            return {"outcome": "error", "reason": reason}
        raise EvalError(f"the Claude API rejected the request: {reason}") from error
    except anthropic.APIConnectionError as error:
        return {"outcome": "error", "reason": f"{type(error).__name__}: {error.message}"}
    except AssertionError:
        # The SDK asserts that the stream had a message, and a stream can end before that. ~keep
        return {"outcome": "error", "reason": CUT_OFF}

    # An alias such as claude-haiku-4-5 is served as the same name with a date. Any other suffix is another model:
    # claude-opus-5-6 is not claude-opus-5. ~keep
    if not re.fullmatch(re.escape(model) + r"(-\d{8})?", message.model):
        raise EvalError(f"asked for the model {model}, but {message.model} answered")
    if message.stop_reason is None:
        return {"outcome": "error", "reason": CUT_OFF}
    sample: dict[str, Any] = {
        "model": message.model,
        "stop_reason": message.stop_reason,
        "usage": {name: getattr(message.usage, name) or 0 for name in USAGE},
    }
    if message.stop_reason != "end_turn":
        return {**sample, "outcome": WITHOUT_ANSWER.get(message.stop_reason, "invalid")}
    files = parse_files("".join(block.text for block in message.content if block.type == "text"), task)
    return {**sample, "outcome": "invalid"} if files is None else {**sample, "outcome": "answered", "files": files}
