"""Time the Python handler bridge from Python, next to the same handler in Rust.

Run it with `mise run bench:binding:python`, which builds `spikard_bench_python` and passes
`--benchmark-only`, or `--benchmark-disable` to call everything once.
"""

from __future__ import annotations

from typing import TYPE_CHECKING

import pytest
import spikard_bench_python
from conversion_handler import handler

if TYPE_CHECKING:
    from pytest_benchmark.fixture import BenchmarkFixture


@pytest.mark.parametrize("case", spikard_bench_python.cases())
@pytest.mark.parametrize("side", ["direct", "bridge"])
def test_conversion(benchmark: BenchmarkFixture, side: str, case: str) -> None:
    """The constructor checks what both handlers answer, so only a correct bridge is timed."""
    conversion = spikard_bench_python.Conversion(case, handler)
    benchmark.group = case
    benchmark(getattr(conversion, side))
