//! Java emission for the HTTP extension: the class that gives an `App` its configuration.
//!
//! alef's Java service class has no method for the configuration, and alef writes `App.java` in a stage that calls no
//! extension hook. The class is therefore a file of its own, which reaches the handle of an `App` by reflection.

use super::service_api::render_file;
use crate::config::HttpExtensionConfig;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::{Result, ensure};
use std::path::PathBuf;

const CONFIGURATOR: &str = "packages/java/src/main/java/dev/spikard/AppConfigurator.java";

/// The members of alef's `App.java` that the class looks up by name.
const APP_MEMBERS: [&str; 2] = [
    "private synchronized OwnerHandleLease borrowOwnerHandle() {",
    "private long handle() {",
];

/// Emit `AppConfigurator.java`. Emits nothing for an API surface without services.
///
/// # Errors
///
/// Returns an error if alef renders no `App.java`, or one without the members that the class needs.
pub fn emit(api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(vec![]);
    }
    check_app_members(&render_file(api, Language::Java, "App.java")?.content)?;
    Ok(vec![GeneratedFile {
        path: PathBuf::from(CONFIGURATOR),
        content: include_str!("../templates/java/AppConfigurator.java.jinja").to_owned(),
        generated_header: true,
    }])
}

fn check_app_members(app: &str) -> Result<()> {
    for member in APP_MEMBERS {
        ensure!(
            app.contains(member),
            "App.java has no `{member}`; check whether an alef template changed"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEMPLATE: &str = include_str!("../templates/java/AppConfigurator.java.jinja");

    /// The committed file, which alef wrote.
    const APP: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/App.java");

    #[test]
    fn the_class_finds_the_members_of_the_app() {
        check_app_members(APP).unwrap();
        for name in ["borrowOwnerHandle", "handle"] {
            assert!(TEMPLATE.contains(&format!("getDeclaredMethod(\"{name}\")")), "{name}");
        }
    }

    #[test]
    fn a_changed_app_is_an_error() {
        let error = check_app_members(&APP.replace("borrowOwnerHandle", "leaseOwnerHandle")).unwrap_err();

        assert!(error.to_string().contains("borrowOwnerHandle"), "{error}");
    }

    #[test]
    fn a_surface_without_services_needs_no_class() {
        let files = emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap();

        assert!(files.is_empty());
    }
}
