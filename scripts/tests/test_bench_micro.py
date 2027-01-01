"""Verify that the micro benchmark runner notices benchmarks that did not run."""

import argparse
import importlib.util
import re
import sys
import tomllib
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SPEC = importlib.util.spec_from_file_location("run_micro", ROOT / "scripts/bench/run_micro.py")
assert SPEC is not None and SPEC.loader is not None
run_micro = importlib.util.module_from_spec(SPEC)
sys.modules[SPEC.name] = run_micro
SPEC.loader.exec_module(run_micro)
Result = run_micro.Result

# The layout criterion 0.8 prints (`CliReport::measurement_complete`), including a comparison with an
# earlier run, which must not count as a second result.
TIMED_OUTPUT = """
router/static/10        time:   [1.2345 µs 1.2400 µs 1.2456 µs]
                        change: [-1.2345% +0.1000% +1.2000%] (p = 0.51 > 0.05)
                        No change in performance detected.
Found 2 outliers among 100 measurements (2.00%)
  2 (2.00%) high mild
router/method_not_allowed/1000
                        time:   [812.10 ns 815.00 ns 818.20 ns]
                        thrpt:  [1.0000 MiB/s 1.1000 MiB/s 1.2000 MiB/s]
                 change:
                        time:   [-1.0000% +0.5000% +2.0000%] (p = 0.40 > 0.05)
                        thrpt:  [-2.0000% -0.5000% +1.0000%]
"""


def unknown_features(command: list[str]) -> list[str]:
    """Return the features a cargo command selects that no crate has. Each must be written as `crate/feature`."""
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("-F", "--features", action="append", default=[])
    selected = parser.parse_known_args(command)[0].features
    unknown = []
    for feature in re.split(r"[ ,]+", ",".join(selected)):
        crate, _, name = feature.rpartition("/")
        manifest = ROOT / "crates" / crate / "Cargo.toml"
        if feature and not (crate and name in tomllib.loads(manifest.read_text(encoding="utf-8")).get("features", {})):
            unknown.append(feature)
    return unknown


class BenchMicroTests(unittest.TestCase):
    """Check the parsing and the count without running cargo."""

    def test_should_read_one_result_per_timed_benchmark(self) -> None:
        """Short ids share the line with the time, long ones do not."""
        assert run_micro.parse_results(TIMED_OUTPUT.splitlines()) == [
            Result("router/static/10", "1.2400 µs"),
            Result("router/method_not_allowed/1000", "815.00 ns"),
        ]

    def test_should_keep_the_confidence_interval_of_each_result(self) -> None:
        """The noise verdict compares the intervals."""
        assert [result.interval for result in run_micro.parse_results(TIMED_OUTPUT.splitlines())] == [
            ("1.2345 µs", "1.2456 µs"),
            ("812.10 ns", "818.20 ns"),
        ]

    def test_should_count_only_smoke_tests_that_succeeded(self) -> None:
        """A benchmark that started but did not finish is not a result."""
        lines = ["Testing parse/a/1\n", "Success\n", "\n", "Testing parse/b/1\n"]
        assert run_micro.parse_results(lines) == [Result("parse/a/1", None)]

    def test_should_accept_exactly_the_expected_benchmarks(self) -> None:
        """The expected set is not a problem."""
        results = [Result("router/a", None), Result("router/b", None)]
        assert run_micro.find_problems(results, {"router": 2}, filtered=False) == []

    def test_should_report_missing_and_unexpected_benchmarks(self) -> None:
        """Every group that differs is named."""
        results = [Result("router/a", None), Result("extra/a", None)]
        problems = run_micro.find_problems(results, {"parse": 1, "router": 2}, filtered=False)
        assert problems == [
            "group 'extra': expected 0 benchmarks, 1 ran",
            "group 'parse': expected 1 benchmarks, 0 ran",
            "group 'router': expected 2 benchmarks, 1 ran",
        ]

    def test_should_fail_when_a_filter_matches_nothing(self) -> None:
        """An empty run must not pass, and a partial one may."""
        assert run_micro.find_problems([], {"router": 2}, filtered=True) == ["the filter matched no benchmark"]
        assert run_micro.find_problems([Result("router/a", None)], {"router": 2}, filtered=True) == []

    def test_should_print_what_each_configuration_adds_to_both_references(self) -> None:
        """The estimates come in different units."""
        results = [
            Result("router/static/10", "9.0000 ms"),
            Result("stack/axum", "800.00 ns"),
            Result("stack/no_middleware", "1.2000 µs"),
            Result("stack/request_id", "1.5000 µs"),
        ]
        assert run_micro.stack_table(results) == (
            "| Configuration | Time | Over axum | Over no middleware |\n"
            "| --- | ---: | ---: | ---: |\n"
            "| `stack/axum` | 800.0 ns | +0.0 ns | -400.0 ns |\n"
            "| `stack/no_middleware` | 1,200.0 ns | +400.0 ns | +0.0 ns |\n"
            "| `stack/request_id` | 1,500.0 ns | +700.0 ns | +300.0 ns |\n"
        )

    def test_should_print_no_difference_without_both_references(self) -> None:
        """A filter can leave out a reference, and a smoke run times nothing."""
        assert run_micro.stack_table([Result("stack/axum", "1.0000 µs")]) == ""
        assert run_micro.stack_table([Result("stack/axum", None), Result("stack/no_middleware", None)]) == ""

    def test_should_say_whether_unregistered_hooks_are_within_noise(self) -> None:
        """Overlapping intervals are noise, and separate ones are not, whatever their units."""
        no_hooks = Result("stack/no_middleware", "1.0000 µs", ("990.00 ns", "1.0100 µs"))
        close = Result("stack/hooks_not_registered", "1.0200 µs", ("1.0050 µs", "1.0300 µs"))
        slower = Result("stack/hooks_not_registered", "1.1000 µs", ("1.0900 µs", "1.1100 µs"))

        within = run_micro.noise_verdict([no_hooks, close])
        assert "adds +20.0 ns" in within
        assert "overlap, so it is within noise" in within
        outside = run_micro.noise_verdict([no_hooks, slower])
        assert "adds +100.0 ns" in outside
        assert "do not overlap, so it is not within noise" in outside

    def test_should_give_no_verdict_without_both_timings(self) -> None:
        """A filter can leave out either benchmark, and a smoke run times nothing."""
        no_hooks = Result("stack/no_middleware", "1.0000 µs", ("990.00 ns", "1.0100 µs"))
        assert run_micro.noise_verdict([no_hooks]) == ""
        assert run_micro.noise_verdict([no_hooks, Result("stack/hooks_not_registered", None)]) == ""

    def test_should_select_only_features_that_the_crates_have(self) -> None:
        """Cargo refuses an unknown feature, and then nothing is measured."""
        for option in (["--features", "spikard-http/di"], ["--features=spikard-http/di"], ["-F", "spikard-http/di"]):
            assert unknown_features([*run_micro.CARGO_BENCH, *option]) == ["spikard-http/di"], option
        assert unknown_features(["cargo", "bench", "-F", "spikard-cli/mcp,spikard-http/di"]) == ["spikard-http/di"]
        assert unknown_features(run_micro.CARGO_BENCH) == []

    def test_should_expect_every_group_of_the_benches(self) -> None:
        """A group that is missing here fails the whole run."""
        sources = [path for crate in ("core", "http") for path in ROOT.glob(f"crates/spikard-{crate}/benches/*/*.rs")]
        groups = {
            group
            for path in sources
            for group in re.findall(r'benchmark_group\("(\w+)"\)', path.read_text(encoding="utf-8"))
        }
        assert groups == set(run_micro.EXPECTED)

    def test_should_expect_the_length_of_the_stack_table(self) -> None:
        """The number of cases is written in the bench and in the script."""
        source = (ROOT / "crates/spikard-http/benches/http_hot_paths/stack.rs").read_text(encoding="utf-8")
        declared = re.search(r"const CASES: \[Case; (\d+)\]", source)
        assert declared is not None
        assert int(declared[1]) == run_micro.EXPECTED["stack"]


if __name__ == "__main__":
    unittest.main()
