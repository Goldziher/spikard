//! Schemas of this repository for tests that need them inside their own project.

use std::path::{Path, PathBuf};

/// Copy a schema from `testing_data/schemas` into `project` and return its path there.
pub fn copy_schema(project: &Path, name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../testing_data/schemas")
        .join(name);
    let target = project.join(name);
    std::fs::copy(&source, &target).unwrap_or_else(|error| panic!("copy {}: {error}", source.display()));
    target
}
