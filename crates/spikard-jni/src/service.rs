// alef renders JNI exports for the `App` service to this path, but no Kotlin or Java class declares them: the
// Android package holds codecs, validation and configuration, not a server. `lib.rs` declares no `service` module.
// This file is listed under `[workspace.ownership]` in `alef.toml` so that alef does not write the exports back. ~keep
