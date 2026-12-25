//! JNI emission for the HTTP extension.

use alef::core::backend::GeneratedFile;
use anyhow::Result;

/// Rewrite the JNI bindings.
///
/// Makes no change. There is no running app to configure: `crates/spikard-jni/src/lib.rs` does not
/// declare a `service` module, so the `nativeAppNew` and `nativeAppRun` functions in the
/// `service.rs` alef writes beside it are not compiled, and no Kotlin or Java source declares them.
/// The Java package runs its app through the C FFI library instead.
///
/// # Errors
///
/// Never fails; always returns `Ok(())`.
pub const fn transform(_files: &mut [GeneratedFile]) -> Result<()> {
    Ok(())
}
