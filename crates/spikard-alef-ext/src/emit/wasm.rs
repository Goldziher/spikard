//! Rewrites of alef's WebAssembly crate, `crates/spikard-wasm`.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::Result;
use std::path::Path;

const LIB: &str = "crates/spikard-wasm/src/lib.rs";

/// Name each type by a crate that `spikard-wasm` depends on.
///
/// alef names some types through the `spikard` facade, which this crate cannot depend on: the facade
/// does not build for `wasm32` (xberg-io/alef#1429).
///
/// # Errors
///
/// Returns an error if alef output no longer names those types that way.
pub fn name_reachable_crates(files: &mut [GeneratedFile]) -> Result<()> {
    let lib = Path::new(LIB);
    replace_exactly(
        files,
        lib,
        "spikard::secret::SecretString",
        "spikard_core::SecretString",
        2,
    )?;
    replace_exactly(files, lib, "<spikard::", "<spikard_http::", 3)
}
