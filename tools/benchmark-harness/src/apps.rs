//! The benchmark apps, as the generator that writes them lists them.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::results::App;
use crate::stream::metrics::Protocol;
use crate::{Error, process};

/// The name of Spikard in result files.
pub const FRAMEWORK: &str = "spikard";

/// The languages whose apps are compared: the baseline and the Tier 1 bindings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Rust,
    Python,
    TypeScript,
    Ruby,
}

impl Language {
    /// Every language, the baseline first.
    pub const ALL: [Self; 4] = [Self::Rust, Self::Python, Self::TypeScript, Self::Ruby];

    /// The name in result files and on the command line.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Rust => "rust",
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Ruby => "ruby",
        }
    }
}

impl std::fmt::Display for Language {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.name())
    }
}

/// How to start an app and what to record about it. Commands run in `directory`, without a shell.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppSpec {
    pub language: Language,
    /// Relative to the file that lists the apps.
    pub directory: PathBuf,
    /// Starts the app on `127.0.0.1` at the port in the environment variable `PORT`. It must become the
    /// app and not wait for it, as `uv run` would, or a profiler would attach to the wrong process.
    pub command: Vec<String>,
    pub workers: u32,
    /// What a user installs, relative to `directory`: a file or a directory.
    pub package: PathBuf,
    /// Commands that print a version, by tool.
    pub tool_versions: BTreeMap<String, Vec<String>>,
    /// Imports spikard in a new process and prints how many milliseconds that took. `None` for Rust.
    pub cold_import: Option<Vec<String>>,
    /// What the app serves besides the HTTP workloads. A stream workload without its protocol is not run.
    #[serde(default)]
    pub protocols: BTreeSet<Protocol>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppList {
    apps: Vec<AppSpec>,
}

/// At most one app for each language, all with the same number of workers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppSet {
    apps: BTreeMap<Language, AppSpec>,
}

impl AppSet {
    /// Read a list with an app for each language.
    ///
    /// # Errors
    /// If the file cannot be read, a language is missing or listed twice, or the apps are not comparable.
    pub fn read(path: &Path) -> Result<Self, Error> {
        Self::load(path, &Language::ALL)
    }

    /// Read a list that may lack an app for some languages.
    ///
    /// # Errors
    /// As for [`AppSet::read`], but for the missing languages.
    pub fn read_available(path: &Path) -> Result<Self, Error> {
        Self::load(path, &[])
    }

    /// Make the directories of the apps absolute, and check the list.
    fn load(path: &Path, required: &[Language]) -> Result<Self, Error> {
        let file = |source| Error::File {
            path: path.to_path_buf(),
            source,
        };
        let text = fs::read_to_string(path).map_err(file)?;
        let path = path.canonicalize().map_err(file)?;
        let base = path.parent().unwrap_or_else(|| Path::new("/"));

        let list: AppList = serde_json::from_str(&text)?;
        let mut problems = Vec::new();
        let mut apps: BTreeMap<Language, AppSpec> = BTreeMap::new();
        for mut app in list.apps {
            app.directory = base.join(&app.directory);
            if app.command.is_empty() {
                problems.push(format!("the {} app has no command", app.language));
            }
            if app.protocols.contains(&Protocol::Mcp) {
                problems.push(format!(
                    "the {} app lists MCP, which the harness cannot drive",
                    app.language
                ));
            }
            if let Some(duplicate) = apps.insert(app.language, app) {
                problems.push(format!("{} has more than one app", duplicate.language));
            }
        }
        for language in required {
            if !apps.contains_key(language) {
                problems.push(format!("{language} has no app"));
            }
        }
        let mut workers = apps.values().map(|app| app.workers);
        if let Some(first) = workers.next()
            && workers.any(|other| other != first)
        {
            problems.push("the apps have different numbers of workers".to_string());
        }

        if problems.is_empty() {
            Ok(Self { apps })
        } else {
            Err(Error::InvalidDocument {
                document: path.display().to_string(),
                problems,
            })
        }
    }

    /// The apps, the baseline first.
    pub fn iter(&self) -> impl Iterator<Item = &AppSpec> {
        self.apps.values()
    }

    /// The app of a language.
    #[must_use]
    pub fn get(&self, language: Language) -> Option<&AppSpec> {
        self.apps.get(&language)
    }
}

impl AppSpec {
    /// What a result file records about the app, but for the time it takes to start.
    ///
    /// # Errors
    /// If a command fails or the package does not exist.
    pub fn describe(&self) -> Result<App, Error> {
        let tool_versions = self
            .tool_versions
            .iter()
            .map(|(tool, command)| Ok((tool.clone(), process::output(command, &self.directory)?)))
            .collect::<Result<_, Error>>()?;
        let cold_import_ms = self
            .cold_import
            .as_ref()
            .map(|command| {
                let printed = process::output(command, &self.directory)?;
                printed.parse().map_err(|_| Error::Tool {
                    tool: command.join(" "),
                    message: format!("printed {printed:?}, expected a number of milliseconds"),
                })
            })
            .transpose()?;
        Ok(App {
            framework: FRAMEWORK.to_string(),
            language: self.language.to_string(),
            workers: self.workers,
            tool_versions,
            image_digests: BTreeMap::new(),
            startup_ms: 0.0,
            cold_import_ms,
            package_bytes: package_bytes(&self.directory.join(&self.package))?,
            container_bytes: None,
        })
    }
}

/// The size of a file, or of all files in a directory. A link in it is not followed, but `path` may be one.
fn package_bytes(path: &Path) -> Result<u64, Error> {
    let file = |source| Error::File {
        path: path.to_path_buf(),
        source,
    };
    let metadata = fs::metadata(path).map_err(file)?;
    if !metadata.is_dir() {
        return Ok(metadata.len());
    }
    let mut bytes = 0;
    for entry in fs::read_dir(path).map_err(file)? {
        let entry = entry.map_err(file)?;
        let kind = entry.file_type().map_err(file)?;
        if kind.is_dir() {
            bytes += package_bytes(&entry.path())?;
        } else if kind.is_file() {
            bytes += entry.metadata().map_err(file)?.len();
        }
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn app(language: Language, workers: u32) -> Value {
        json!({
            "language": language,
            "directory": language.name(),
            "command": ["./app"],
            "workers": workers,
            "package": ".",
            "tool_versions": {},
            "cold_import": null
        })
    }

    fn read(apps: &[Value]) -> Result<AppSet, Error> {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("apps.json");
        fs::write(&path, json!({ "apps": apps }).to_string()).expect("a writable directory");
        AppSet::read(&path)
    }

    fn problems(apps: &[Value]) -> Vec<String> {
        match read(apps) {
            Err(Error::InvalidDocument { problems, .. }) => problems,
            other => panic!("expected an invalid document, got {other:?}"),
        }
    }

    #[test]
    fn should_read_four_apps_with_the_baseline_first() {
        let apps = read(&[
            app(Language::Ruby, 1),
            app(Language::Python, 1),
            app(Language::Rust, 1),
            app(Language::TypeScript, 1),
        ])
        .expect("a complete list");
        let languages: Vec<Language> = apps.iter().map(|app| app.language).collect();
        assert_eq!(languages, Language::ALL);
        let ruby = apps.get(Language::Ruby).expect("the app of Ruby");
        assert!(ruby.directory.is_absolute() && ruby.directory.ends_with("ruby"));
    }

    #[test]
    fn should_reject_missing_and_duplicate_apps() {
        assert_eq!(
            problems(&[
                app(Language::Rust, 1),
                app(Language::Python, 1),
                app(Language::Python, 1),
                app(Language::TypeScript, 1),
            ]),
            ["python has more than one app", "ruby has no app"]
        );
    }

    #[test]
    fn should_reject_apps_with_different_numbers_of_workers() {
        let apps = Language::ALL.map(|language| app(language, if language == Language::Ruby { 2 } else { 1 }));
        assert_eq!(problems(&apps), ["the apps have different numbers of workers"]);
    }

    #[test]
    fn should_read_an_incomplete_list_when_asked_to() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("apps.json");
        let mut rust = app(Language::Rust, 1);
        rust["protocols"] = json!(["sse", "websocket"]);
        fs::write(&path, json!({ "apps": [rust] }).to_string()).expect("a writable directory");

        let apps = AppSet::read_available(&path).expect("a list of one app");
        assert_eq!(apps.iter().count(), 1);
        let rust = apps.get(Language::Rust).expect("the app of Rust");
        assert_eq!(rust.protocols, BTreeSet::from([Protocol::Sse, Protocol::WebSocket]));
        assert!(AppSet::read(&path).is_err());
    }

    #[test]
    fn should_reject_a_protocol_the_harness_cannot_drive() {
        let mut apps = Language::ALL.map(|language| app(language, 1));
        apps[0]["protocols"] = json!(["mcp"]);
        assert_eq!(
            problems(&apps),
            ["the rust app lists MCP, which the harness cannot drive"]
        );
    }

    #[test]
    fn should_describe_an_app() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        fs::create_dir(directory.path().join("nested")).expect("a writable directory");
        fs::write(directory.path().join("a"), "12345").expect("a writable directory");
        fs::write(directory.path().join("nested/b"), "123").expect("a writable directory");
        let mut spec: AppSpec = serde_json::from_value(app(Language::Python, 1)).expect("a valid app");
        spec.directory = directory.path().to_path_buf();
        spec.tool_versions = BTreeMap::from([("tool".to_string(), ["echo", "1.2.3"].map(String::from).to_vec())]);
        spec.cold_import = Some(["echo", "80.5"].map(String::from).to_vec());

        let description = spec.describe().expect("commands that succeed");
        assert_eq!(description.tool_versions["tool"], "1.2.3");
        assert_eq!(description.cold_import_ms, Some(80.5));
        assert_eq!(description.package_bytes, 8);

        spec.cold_import = Some(["echo", "fast"].map(String::from).to_vec());
        assert!(matches!(spec.describe(), Err(Error::Tool { .. })));
    }
}
