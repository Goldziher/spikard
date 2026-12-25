//! Runs a benchmark for a stopwatch, or for the instruction-count gate.
//!
//! `tools/benchmark-harness/instructions/gate.py` runs the benches under callgrind with `--test` and
//! `SPIKARD_COUNT_INSTRUCTIONS` set. Callgrind then counts only what runs inside [`measured_region`], which
//! the gate finds by its name. The inputs are made before the region, so their cost is not counted.
//!
//! The bench target of `spikard-http` includes this file too.

use criterion::{BatchSize, Bencher};
use std::hint::black_box;
use std::iter::repeat_with;
use std::time::Instant;

/// Calls in one count. A multiple of the size of every input pool, and enough of them that the random
/// seeds of the hash maps even out.
const CALLS: usize = 256;

/// Whether callgrind counts this run.
pub fn enabled() -> bool {
    std::env::var_os("SPIKARD_COUNT_INSTRUCTIONS").is_some()
}

#[inline(never)]
fn measured_region(work: &mut dyn FnMut()) {
    work();
    // Without this the call above could become a jump, and the region would end where it starts.
    black_box(());
}

/// Counts one benchmark. `make_input` runs outside the region and `work` once inside it, with all inputs.
pub fn count<I>(bencher: &mut Bencher<'_>, mut make_input: impl FnMut() -> I, mut work: impl FnMut(Vec<I>)) {
    bencher.iter_custom(|_| {
        let mut inputs: Vec<I> = repeat_with(&mut make_input).take(CALLS).collect();
        let start = Instant::now();
        measured_region(&mut || work(std::mem::take(&mut inputs)));
        start.elapsed()
    });
}

/// `Bencher::iter`, or a count of the same routine.
pub fn iter<O>(bencher: &mut Bencher<'_>, mut routine: impl FnMut() -> O) {
    if enabled() {
        count(
            bencher,
            || (),
            |inputs| {
                for () in inputs {
                    black_box(routine());
                }
            },
        );
    } else {
        bencher.iter(routine);
    }
}

/// `Bencher::iter_batched` with small inputs, or a count of the same routine.
#[allow(
    dead_code,
    reason = "each bench target compiles this file and spikard-http has its own asynchronous version"
)]
pub fn iter_batched<I, O>(bencher: &mut Bencher<'_>, make_input: impl FnMut() -> I, mut routine: impl FnMut(I) -> O) {
    if enabled() {
        count(bencher, make_input, |inputs| {
            for input in inputs {
                black_box(routine(input));
            }
        });
    } else {
        bencher.iter_batched(make_input, routine, BatchSize::SmallInput);
    }
}
