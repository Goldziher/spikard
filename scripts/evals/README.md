# Agent evaluation

`llms-full.txt` should be enough for an agent to write a working Spikard service. This evaluation measures it: a model
gets the file and one task per example topic, and the tests of the example grade the program it writes. It covers the
Tier 1 languages Python, TypeScript and Ruby. No result is recorded in this repository.

Each task is attempted three times with the file, and three times with an empty one. The second pass is the control. It
shows what the model knows without the documentation, so a result counts only when the control passes fewer tasks.

## Run it

Build the documentation and the package, then start the evaluation with a Claude API key in the environment:

```bash
mise run docs:build
mise run examples:python
export ANTHROPIC_API_KEY=...
uv run --no-project --exclude-newer 2026-12-24T00:00:00Z --with-requirements scripts/evals/requirements.txt \
  python scripts/evals/agent_eval.py run python
```

This sends 30 requests, which cost money: five topics, three attempts, with and without the documentation.
`--repetitions 1` sends ten. `--model` chooses another Claude model. The default, `claude-opus-5-6`, is not available to an
organization with zero data retention.

The program that the model writes runs on your machine with your rights. The tests get no variable whose name looks like a
secret, but this is no sandbox. Use a machine that has nothing to lose, or the workflow.

The workflow **Agent Evaluation** starts only by hand and reads the key from the repository secret `ANTHROPIC_API_KEY`. The
job with the key does not run the programs. The job that runs them gets no repository secret, and it saves no cache
after it ran them. It uploads one file per language, `agent-eval-LANGUAGE.json`.

## Read the result

```text
- with llms-full.txt: N tasks attempted, N passed (N%)
- with an empty context: N tasks attempted, N passed (N%)
```

| Exit status | Meaning |
| --- | --- |
| 0 | At least `pass_threshold` of the attempts with the file passed, and the control passed fewer |
| 1 | One of the two does not hold |
| 2 | There is no result: the key is missing, a request failed, or an example does not pass its own tests |

- **An attempt passes** when every test of the example passes. A refused, truncated or malformed answer is an attempt that
  did not pass. A request that failed, or lost its connection, is not an attempt, and then the run has no pass rate.
- **The threshold** in `tasks.toml` is a policy that was chosen before any run. Change it in a pull request that says why.
- **A topic can be easy to copy.** The guides and `llms-full.txt` contain programs from the same examples. The last column of
  the result says whether the file has the whole program of a topic word for word. For such a topic, a pass shows that the model
  found the program, not that the text explains the API.
- **Small numbers.** With three attempts per topic, one attempt changes the pass rate of a language by several points.
  Compare two releases only with the same model, effort and tasks, which the result file records.

## Handle a failure

The result file has the program and the end of the test output of every failed attempt. Read them before you decide:

1. The documentation does not show what the task needs, or shows it wrongly. Open an issue with the type `docs` for the
   page or the example.
2. The task does not state something that the test checks. Correct `tasks.toml`.
3. The model made a mistake that the documentation covers. Note it, and change nothing.

## Add a topic

A new example in Python, TypeScript or Ruby needs a prompt in `tasks.toml`, and a topic needs an example in all three
languages. The evaluation stops when the topics differ. An example that cannot be a task goes into `[excluded]` in the
same file, with the reason. An example that only one language has goes into `[languages.<name>.excluded]`. State what the tests check, and leave the Spikard API to the documentation. Then run the
tests, which need no key and send no request:

```bash
python3 scripts/evals/tests/test_agent_eval.py
```
