"""Run the criterion benches of the Python bridge inside this interpreter.

`mise run bench:binding:python` builds `spikard_bench_python` and starts this script with
`REPORT OUTPUT [--smoke]`. REPORT receives the ids of the benches that ran, OUTPUT is criterion's directory.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import spikard_bench_python
from conversion_handler import handler


def main() -> None:
    """Run every case and write the report."""
    report, output, *flags = sys.argv[1:]
    finished = spikard_bench_python.run(handler, output, "--smoke" in flags)
    Path(report).write_text(json.dumps(finished), encoding="utf-8")


if __name__ == "__main__":
    main()
