//! Command line of the mutation check, for `scripts/ci/python/mutation_check.py`.
//!
//! ```text
//! e2e-mutation plan LANGUAGE...
//! e2e-mutation variant LANGUAGE [--remove CATEGORY] [--replay CATEGORY]
//! ```
//!
//! `plan` prints every pair of a language and a fixture category as JSON. `variant` prints the files in
//! which a variant harness differs from the generated one, as a JSON object from path to content. Neither
//! writes a file. Run it from the repository root, where `alef.toml` is.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;

use alef::core::config::NewAlefConfig;
use alef::{E2eConfig, FixtureGroup, ResolvedCrateConfig, group_fixtures, load_fixtures};
use anyhow::{Context, Result, bail};
use spikard_e2e_http::behaviour::Catalogue;
use spikard_e2e_http::capability::Gaps;
use spikard_e2e_http::mutation::{VariantRequest, matrix, variant};

const CONFIG: &str = "alef.toml";
const USAGE: &str = "usage: e2e-mutation plan LANGUAGE... | variant LANGUAGE [--remove CATEGORY] [--replay CATEGORY]";

fn load() -> Result<(ResolvedCrateConfig, E2eConfig, Vec<FixtureGroup>)> {
    let text = std::fs::read_to_string(CONFIG).with_context(|| format!("cannot read {CONFIG}"))?;
    let config: NewAlefConfig = toml::from_str(&text).with_context(|| format!("cannot parse {CONFIG}"))?;
    for config in config.resolve()? {
        if let Some(e2e) = config.e2e.clone() {
            let groups = group_fixtures(&load_fixtures(Path::new(&e2e.fixtures))?);
            return Ok((config, e2e, groups));
        }
    }
    bail!("{CONFIG} has no [crates.e2e] table")
}

fn plan(languages: &[String]) -> Result<String> {
    if languages.is_empty() {
        bail!(USAGE);
    }
    let (_, e2e, groups) = load()?;
    let catalogue = Catalogue::load(Path::new(&e2e.fixtures))?;
    let pairs = matrix(languages, &groups, &catalogue, &Gaps::load()?)?;
    Ok(serde_json::to_string(&pairs)?)
}

fn render(arguments: &[String]) -> Result<String> {
    let Some((language, options)) = arguments.split_first() else {
        bail!(USAGE);
    };
    let mut request = VariantRequest::default();
    for option in options.chunks(2) {
        match option {
            [flag, category] if flag == "--remove" => request.remove = Some(category.as_str()),
            [flag, category] if flag == "--replay" => request.replay = Some(category.as_str()),
            _ => bail!(USAGE),
        }
    }
    let (config, e2e, groups) = load()?;
    let files: BTreeMap<_, _> = variant(language, request, &groups, &e2e, &config)?
        .into_iter()
        .map(|file| (file.path, file.content))
        .collect();
    Ok(serde_json::to_string(&files)?)
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let output = match arguments.split_first() {
        Some((command, rest)) if command == "plan" => plan(rest)?,
        Some((command, rest)) if command == "variant" => render(rest)?,
        _ => bail!(USAGE),
    };
    writeln!(std::io::stdout().lock(), "{output}")?;
    Ok(())
}
