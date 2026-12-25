//! The examples of this package, which the tests start as apps of their own.

use std::env::consts::EXE_SUFFIX;
use std::path::{Path, PathBuf};

/// The executable of the example `name`. Cargo builds the examples of a package before it runs all its tests.
///
/// Cargo states only where the binaries of a package are. That directory holds `examples` for every target
/// directory, profile and target triple. The path of the running test says nothing: it is in the build
/// directory, whose layout cargo changes.
pub fn path(name: &str) -> PathBuf {
    let binary = Path::new(env!("CARGO_BIN_EXE_benchmark-harness"));
    let app = binary.with_file_name("examples").join(format!("{name}{EXE_SUFFIX}"));
    assert!(
        app.is_file(),
        "{} is not built: run `cargo build -p benchmark-harness --examples` with the options of the test",
        app.display()
    );
    app
}

#[test]
fn should_find_every_example() {
    for name in ["reference_app", "stream_app"] {
        assert_eq!(path(name).file_stem().and_then(|stem| stem.to_str()), Some(name));
    }
}

#[test]
#[should_panic(expected = "is not built")]
fn should_fail_for_an_example_that_is_not_built() {
    path("no_such_example");
}
