# Benchmarks

Spikard measures what its Python, TypeScript and Ruby bindings cost. The same small app is generated for each
binding and for Rust, and all four run the same workloads on one host. The difference from the Rust app is the
overhead of the binding.

This page does not compare Spikard with other frameworks. [ADR 0035](adr/0035-restore-benchmarks-as-an-in-repo-gate-and-an-external-comparison-suite.md)
sets the conditions for publishing such a comparison, and they are not met.

Read [how the results are measured](benchmarks-methodology.md) before you draw conclusions from them.

## Results

--8<-- "benchmark-results/page/results.md"
