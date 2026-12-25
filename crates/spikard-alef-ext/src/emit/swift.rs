//! Swift emission for HTTP extension — stub (Phase D deferred).

use crate::config::HttpExtensionConfig;
use crate::emit::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use std::path::Path;

/// The handler bridge of the Swift package.
const HANDLER_BRIDGE: &str = "packages/swift/rust/src/extern_callbacks.rs";

/// The argument that the handler bridge of alef declares whatever `dispatch_extra_params` in `alef.toml` says.
const EXTRA_ARGUMENT: &str = "        _request: spikard::Request<spikard::Body>,\n";

/// Emit Swift HTTP extension files.
///
/// # Errors
///
/// Never fails; always returns `Ok(vec![])`.
pub fn emit(_api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    if !cfg.lifecycle_hooks.is_empty() {
        tracing::debug!(
            "lifecycle hook emission not implemented for swift ({} hooks)",
            cfg.lifecycle_hooks.len()
        );
    }
    Ok(vec![])
}

/// Rewrite the Swift bindings: drop the argument that `spikard::Handler::call` does not have.
///
/// # Errors
///
/// Returns an error if the handler bridge has an unexpected form, for example because alef no longer writes the
/// argument. This function is then no longer needed.
pub fn transform(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    drop_extra_argument(files)
}

fn drop_extra_argument(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(files, Path::new(HANDLER_BRIDGE), EXTRA_ARGUMENT, "", 1)
}

#[cfg(test)]
mod tests {
    use super::{HANDLER_BRIDGE, drop_extra_argument, transform};
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::ApiSurface;

    fn bridge(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: HANDLER_BRIDGE.into(),
            content: content.to_owned(),
            generated_header: false,
        }
    }

    #[test]
    fn the_handler_bridge_takes_the_request_data_only() {
        let mut files = vec![bridge(
            "    fn call(\n        &self,\n        _request: spikard::Request<spikard::Body>,\n        \
             request_data: spikard::RequestData,\n    )",
        )];

        drop_extra_argument(&mut files).unwrap();

        assert_eq!(
            files[0].content,
            "    fn call(\n        &self,\n        request_data: spikard::RequestData,\n    )"
        );
    }

    #[test]
    fn a_bridge_of_another_form_is_an_error() {
        assert!(drop_extra_argument(&mut [bridge("fn call(&self, request_data: spikard::RequestData)")]).is_err());
    }

    #[test]
    fn an_api_without_a_service_has_no_bridge() {
        transform(&ApiSurface::default(), &mut []).unwrap();
    }
}
