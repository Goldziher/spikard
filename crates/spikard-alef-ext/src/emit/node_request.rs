//! Passes the raw body of a request to a Node handler outside the JSON value of the request.
//!
//! alef converts the whole request to one `serde_json::Value`. napi converts at most 1,000,000 values
//! of it, so a handler could not receive a body of 1 MiB.

use super::rewrite::replace_exactly;
use super::service_api::SERVICE_FILE;
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::{Context as _, Result};
use std::path::Path;

/// The type that alef passes to a handler.
const ALEF_HANDLER: &str = "ThreadsafeFunction<serde_json::Value, ";

/// The replacement for [`ALEF_HANDLER`].
const HANDLER: &str = "ThreadsafeFunction<HandlerRequest, ";

/// Make the handler bridge of [`take_over`] pass a `HandlerRequest`.
///
/// Does nothing for an API surface whose services have no handler.
///
/// # Errors
///
/// Returns an error if alef rendered the bridge in an unknown form.
///
/// [`take_over`]: crate::emit::service_api::take_over
pub fn pass_raw_body_apart(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let registrations = || api.services.iter().flat_map(|service| &service.registrations);
    let Some(contract) = api
        .handler_contracts
        .iter()
        .find(|contract| registrations().any(|registration| registration.callback_contract == contract.trait_name))
    else {
        return Ok(());
    };
    let request = contract.wire_param_name.as_deref().unwrap_or("request");

    let path = Path::new("crates/spikard-node/src").join(SERVICE_FILE);
    let handlers = files
        .iter()
        .find(|file| file.path == path)
        .with_context(|| format!("{}: not among the generated files", path.display()))?
        .content
        .matches(ALEF_HANDLER)
        .count();
    replace_exactly(
        files,
        &path,
        &format!("let req_json = serde_json::to_value(&{request})"),
        &format!("let req_json = HandlerRequest::new({request})"),
        1,
    )?;
    replace_exactly(files, &path, ALEF_HANDLER, HANDLER, handlers)?;
    for file in files.iter_mut().filter(|file| file.path == path) {
        file.content
            .push_str(include_str!("../templates/napi/node_request.rs.jinja"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{ALEF_HANDLER, HANDLER, pass_raw_body_apart};
    use crate::emit::service_api::{SERVICE_FILE, crate_config, render_named, surface_with_route};
    use alef::core::config::Language;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");

    #[test]
    fn every_handler_of_the_alef_glue_takes_the_request_apart_from_its_body() {
        let api = surface_with_route();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let mut service = render_named(&api, Language::Node, &config, "service.rs").unwrap();
        service.path.set_file_name(SERVICE_FILE);
        let handlers = service.content.matches(ALEF_HANDLER).count();
        let mut files = [service];

        pass_raw_body_apart(&api, &mut files).unwrap();

        let content = &files[0].content;
        assert!(handlers > 0);
        assert_eq!(content.matches(HANDLER).count(), handlers);
        assert!(!content.contains(ALEF_HANDLER));
        assert!(content.contains("let req_json = HandlerRequest::new(request)"));
        assert!(content.contains("pub struct HandlerRequest {"));
    }

    #[test]
    fn missing_service_glue_is_an_error() {
        let error = pass_raw_body_apart(&surface_with_route(), &mut []).unwrap_err();
        assert!(error.to_string().ends_with("not among the generated files"));
    }
}
