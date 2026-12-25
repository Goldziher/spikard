//! JNI emission for the HTTP extension.

use alef::core::backend::GeneratedFile;
use anyhow::Result;

/// Rewrite the JNI bindings.
///
/// Makes no change yet. `files` holds `crates/spikard-jni/src/lib.rs` only. That file does not
/// declare a `service` module, so the `service.rs` alef writes beside it is not compiled.
///
/// # Errors
///
/// Never fails; always returns `Ok(())`.
pub const fn transform(_files: &mut [GeneratedFile]) -> Result<()> {
    Ok(())
}
