# Published benchmark results

The docs page `docs/benchmarks.md` is built from the result files in this directory. It has either no result
files, or `rust.json`, `python.json`, `typescript.json` and `ruby.json` from one run. The old set is replaced by the
new one; git keeps the history.

The files are written by the workflow `.github/workflows/bench-overhead.yaml`, which runs `mise run bench:overhead` on a
benchmark host and uploads them as the artifact `benchmark-results`. Do not edit them: the build of the page computes
the medians and ratios again, and fails if they do not follow from the samples.

## Before you publish

- [ ] The commit of the run contains "Pass request bodies as bytes and build host objects directly in bindings"
  and "Validate request bodies without cloning the instance".
- [ ] The harness ran on a benchmark host in a workflow of this repository. Without one, the files have no link
  to a workflow run, and the page is not built.
- [ ] The noise floor was measured on that host and passed with `--noise-floor`.
- [ ] No file is a comparison with another framework. Those stay unpublished until the comparison suite has run
  twice with agreeing results (ADR 0035).

Copy the four files of the artifact here, then check them and look at the tables:

```sh
cargo run --package benchmark-harness -- page
cat benchmark-results/page/results.md
```
