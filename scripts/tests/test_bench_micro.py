"""Verify that the micro benchmark runner notices benchmarks that did not run."""

import importlib.util
import sys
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


class BenchMicroTests(unittest.TestCase):
    """Check the parsing and the count without running cargo."""

    def test_should_read_one_result_per_timed_benchmark(self) -> None:
        """Short ids share the line with the time, long ones do not."""
        assert run_micro.parse_results(TIMED_OUTPUT.splitlines()) == [
            Result("router/static/10", "1.2400 µs"),
            Result("router/method_not_allowed/1000", "815.00 ns"),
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


if __name__ == "__main__":
    unittest.main()
