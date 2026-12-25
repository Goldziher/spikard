//! Toolchain checks for a user's project.
//!
//! `spikard generate` writes code without starting a process. This module is the counterpart that
//! does: it finds the language tools of a project and runs its checks. Tools come from the
//! project's own directories first and from `PATH` second, never from a path fixed when the
//! `spikard` binary was built.

use crate::operations::Language;
use crate::workspace::ProjectPath;
use clap::Args;
use serde::{Deserialize, Serialize};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use thiserror::Error;

/// Directories of a project that hold project-local executables.
const PROJECT_BIN_DIRS: [&str; 4] = [".venv/bin", ".venv/Scripts", "node_modules/.bin", "vendor/bin"];

/// Parses every Python file of the project without importing it or writing bytecode.
///
/// It has to run with `-I`: with `-c` alone, Python searches the working directory first, so an `ast.py` of the
/// project would run instead of the standard module.
const PYTHON_SYNTAX_SCRIPT: &str = r#"
import ast, os, sys

failed = False
for root, dirs, files in os.walk("."):
    dirs[:] = [d for d in dirs if not d.startswith(".") and d not in ("node_modules", "venv", "__pycache__")]
    for name in files:
        if name.endswith(".py"):
            path = os.path.join(root, name)
            try:
                with open(path, "rb") as source:
                    ast.parse(source.read(), path)
            except (SyntaxError, ValueError) as error:
                failed = True
                print(f"{path}: {error}", file=sys.stderr)
sys.exit(1 if failed else 0)
"#;

/// Errors that stop the doctor before it can report.
#[derive(Debug, Error)]
pub enum DoctorError {
    /// The project directory does not exist or is not a directory
    #[error("'{path}' is not a directory")]
    NotADirectory { path: PathBuf },

    /// No manifest of a supported language was found and no language was requested
    #[error(
        "No language manifest found in '{path}' (looked for pyproject.toml, package.json, Cargo.toml, Gemfile, \
         composer.json and mix.exs); pass --lang to choose a language"
    )]
    NoLanguageDetected { path: PathBuf },
}

/// Find the language tools of a project and run its checks.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct DoctorRequest {
    /// Root of the project to check
    #[arg(long = "dir", short = 'd', default_value_os_t = default_directory())]
    #[serde(default = "default_directory")]
    pub directory: ProjectPath,

    /// Language to check (default: every language with a manifest in the project). Repeat for multiple.
    #[arg(long = "lang", short = 'l', value_enum)]
    #[serde(default)]
    pub languages: Vec<Language>,
}

fn default_directory() -> ProjectPath {
    ProjectPath::from(".")
}

/// A tool the doctor looked for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ToolStatus {
    /// Executable name
    pub name: String,
    /// Where it was found, or `None` if it is not available
    pub path: Option<PathBuf>,
}

/// Result of one check.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "status")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum CheckOutcome {
    /// The tool ran and succeeded
    Passed,
    /// The tool ran and reported problems, or could not be started
    Failed {
        /// Output of the tool
        output: String,
    },
    /// The check did not run
    NotRun {
        /// Why it did not run
        reason: String,
    },
}

/// One toolchain check and its result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct CheckReport {
    /// Command line of the check, relative to the project root
    pub command: String,
    /// Result of the check
    #[serde(flatten)]
    pub outcome: CheckOutcome,
}

/// Tools and checks of one language.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct LanguageReport {
    /// Language that was checked
    pub language: Language,
    /// Tools the doctor looked for
    pub tools: Vec<ToolStatus>,
    /// Checks of this language
    pub checks: Vec<CheckReport>,
}

/// Report over all inspected languages.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct DoctorReport {
    /// Project root that was checked
    pub project_dir: PathBuf,
    /// One entry per inspected language
    pub languages: Vec<LanguageReport>,
}

impl DoctorReport {
    /// Number of checks whose tool was started.
    #[must_use]
    pub fn checks_run(&self) -> usize {
        self.checks()
            .filter(|check| !matches!(check.outcome, CheckOutcome::NotRun { .. }))
            .count()
    }

    /// Number of checks that failed.
    #[must_use]
    pub fn checks_failed(&self) -> usize {
        self.checks()
            .filter(|check| matches!(check.outcome, CheckOutcome::Failed { .. }))
            .count()
    }

    /// Whether at least one check ran and none failed.
    #[must_use]
    pub fn is_healthy(&self) -> bool {
        self.checks_run() > 0 && self.checks_failed() == 0
    }

    fn checks(&self) -> impl Iterator<Item = &CheckReport> {
        self.languages.iter().flat_map(|language| &language.checks)
    }
}

/// Static description of a check.
struct CheckSpec {
    tool: &'static str,
    args: &'static [&'static str],
    /// Text shown instead of `args`, for arguments that are not readable
    display_args: Option<&'static str>,
    /// Files of which one must exist in the project; empty means the check always applies
    config_files: &'static [&'static str],
}

impl CheckSpec {
    const fn new(tool: &'static str, args: &'static [&'static str]) -> Self {
        Self {
            tool,
            args,
            display_args: None,
            config_files: &[],
        }
    }

    const fn configured_by(mut self, config_files: &'static [&'static str]) -> Self {
        self.config_files = config_files;
        self
    }

    const fn displayed_as(mut self, display_args: &'static str) -> Self {
        self.display_args = Some(display_args);
        self
    }

    fn command_line(&self) -> String {
        let args = self.display_args.map_or_else(|| self.args.join(" "), ToOwned::to_owned);
        format!("{} {args}", self.tool)
    }
}

/// Inspect a project: find its language tools and run its checks.
///
/// Without `languages`, every language with a manifest in the project is checked.
///
/// # Errors
///
/// Returns an error if the project directory does not exist, or if no language was requested and
/// none is recognised. A missing tool or a failing check is part of the report, not an error.
pub fn run(project_dir: &Path, languages: &[Language]) -> Result<DoctorReport, DoctorError> {
    run_with_path(project_dir, languages, std::env::var_os("PATH").as_deref())
}

fn run_with_path(
    project_dir: &Path,
    languages: &[Language],
    search_path: Option<&OsStr>,
) -> Result<DoctorReport, DoctorError> {
    // An absolute root keeps project-local tools valid after the working directory changes.
    let project_dir = std::path::absolute(project_dir).unwrap_or_else(|_| project_dir.to_path_buf());
    if !project_dir.is_dir() {
        return Err(DoctorError::NotADirectory { path: project_dir });
    }

    let languages = if languages.is_empty() {
        Language::ALL
            .into_iter()
            .filter(|language| project_dir.join(manifest_file(*language)).is_file())
            .collect()
    } else {
        languages.to_vec()
    };
    if languages.is_empty() {
        return Err(DoctorError::NoLanguageDetected { path: project_dir });
    }

    let languages = languages
        .into_iter()
        .map(|language| inspect_language(&project_dir, language, search_path))
        .collect();
    Ok(DoctorReport { project_dir, languages })
}

fn inspect_language(project_dir: &Path, language: Language, search_path: Option<&OsStr>) -> LanguageReport {
    let tools: Vec<ToolStatus> = language_tools(language)
        .iter()
        .map(|name| ToolStatus {
            name: (*name).to_string(),
            path: find_tool(project_dir, name, search_path),
        })
        .collect();

    let checks = language_checks(language)
        .iter()
        .map(|check| CheckReport {
            command: check.command_line(),
            outcome: run_check(project_dir, check, &tools),
        })
        .collect();

    LanguageReport {
        language,
        tools,
        checks,
    }
}

fn run_check(project_dir: &Path, check: &CheckSpec, tools: &[ToolStatus]) -> CheckOutcome {
    if !check.config_files.is_empty() && !check.config_files.iter().any(|file| project_dir.join(file).exists()) {
        return CheckOutcome::NotRun {
            reason: format!("the project has no {}", check.config_files.join(" or ")),
        };
    }

    let tool_path = tools
        .iter()
        .find(|tool| tool.name == check.tool)
        .and_then(|tool| tool.path.as_deref());
    let Some(tool_path) = tool_path else {
        return CheckOutcome::NotRun {
            reason: format!("{} was not found", check.tool),
        };
    };

    match Command::new(tool_path)
        .args(check.args)
        .current_dir(project_dir)
        // The checks run code of the project, and their output goes back to the MCP client.
        .env_remove(crate::MCP_TOKEN_VARIABLE)
        .output()
    {
        Ok(output) if output.status.success() => CheckOutcome::Passed,
        Ok(output) => {
            let text = [output.stdout, output.stderr]
                .iter()
                .map(|bytes| String::from_utf8_lossy(bytes).trim().to_string())
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            CheckOutcome::Failed {
                output: if text.is_empty() {
                    output.status.to_string()
                } else {
                    text
                },
            }
        }
        Err(error) => CheckOutcome::Failed {
            output: format!("could not start {}: {error}", tool_path.display()),
        },
    }
}

/// Find an executable in the project's own directories, then on `search_path`.
fn find_tool(project_dir: &Path, name: &str, search_path: Option<&OsStr>) -> Option<PathBuf> {
    let project_dirs = PROJECT_BIN_DIRS.iter().map(|dir| project_dir.join(dir));
    // Relative entries are skipped: they would resolve against the project that is checked.
    let path_dirs = search_path
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| dir.is_absolute());

    project_dirs
        .chain(path_dirs)
        .flat_map(|dir| executable_names(name).map(move |file| dir.join(file)))
        .find(|candidate| is_executable(candidate))
}

#[cfg(windows)]
fn executable_names(name: &str) -> impl Iterator<Item = String> + use<> {
    ["exe", "cmd", "bat", "com"]
        .map(|extension| format!("{name}.{extension}"))
        .into_iter()
}

#[cfg(not(windows))]
fn executable_names(name: &str) -> impl Iterator<Item = String> + use<> {
    std::iter::once(name.to_string())
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;

    const ANY_EXECUTE_BIT: u32 = 0o111;
    path.metadata()
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & ANY_EXECUTE_BIT != 0)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

const fn manifest_file(language: Language) -> &'static str {
    match language {
        Language::Python => "pyproject.toml",
        Language::TypeScript => "package.json",
        Language::Rust => "Cargo.toml",
        Language::Ruby => "Gemfile",
        Language::Php => "composer.json",
        Language::Elixir => "mix.exs",
    }
}

const fn language_tools(language: Language) -> &'static [&'static str] {
    match language {
        Language::Python => &["python3", "pyrefly", "ruff"],
        Language::TypeScript => &["node", "tsc"],
        Language::Rust => &["cargo"],
        Language::Ruby => &["ruby", "bundle"],
        Language::Php => &["php", "composer", "phpstan"],
        Language::Elixir => &["elixir", "mix"],
    }
}

fn language_checks(language: Language) -> Vec<CheckSpec> {
    match language {
        Language::Python => vec![
            CheckSpec::new("python3", &["-I", "-c", PYTHON_SYNTAX_SCRIPT]).displayed_as("(parse every .py file)"),
            CheckSpec::new("pyrefly", &["check"]),
            CheckSpec::new("ruff", &["check", "."]),
        ],
        Language::TypeScript => {
            vec![CheckSpec::new("tsc", &["--noEmit"]).configured_by(&["tsconfig.json"])]
        }
        Language::Rust => vec![
            CheckSpec::new("cargo", &["check", "--all-targets"]),
            CheckSpec::new("cargo", &["clippy", "--all-targets", "--", "-D", "warnings"]),
        ],
        Language::Ruby => vec![
            CheckSpec::new("bundle", &["exec", "steep", "check"]).configured_by(&["Steepfile"]),
            CheckSpec::new("bundle", &["exec", "rubocop"]).configured_by(&[".rubocop.yml"]),
        ],
        Language::Php => vec![
            CheckSpec::new("composer", &["validate", "--no-interaction"]),
            CheckSpec::new("phpstan", &["analyse", "--no-progress"])
                .configured_by(&["phpstan.neon", "phpstan.neon.dist"]),
        ],
        Language::Elixir => vec![
            CheckSpec::new("mix", &["compile", "--warnings-as-errors"]),
            CheckSpec::new("mix", &["format", "--check-formatted"]),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[cfg(unix)]
    fn write_tool(path: &Path, script: &str) {
        use std::os::unix::fs::PermissionsExt;

        fs::create_dir_all(path.parent().expect("tool has a parent")).expect("create tool dir");
        fs::write(path, format!("#!/bin/sh\n{script}\n")).expect("write tool");
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).expect("make tool executable");
    }

    #[test]
    fn every_check_uses_a_tool_that_is_reported() {
        for language in Language::ALL {
            for check in language_checks(language) {
                assert!(
                    language_tools(language).contains(&check.tool),
                    "{language:?} runs {} but does not report it",
                    check.tool
                );
            }
        }
    }

    #[test]
    fn reports_missing_tools_and_runs_nothing_without_a_path() {
        let project = tempdir().expect("temp dir");
        fs::write(project.path().join("mix.exs"), "").expect("write manifest");

        let report = run_with_path(project.path(), &[], None).expect("doctor should report");

        assert_eq!(report.languages.len(), 1);
        assert_eq!(report.languages[0].language, Language::Elixir);
        assert!(report.languages[0].tools.iter().all(|tool| tool.path.is_none()));
        assert_eq!(report.checks_run(), 0);
        assert!(!report.is_healthy());
    }

    #[test]
    fn rejects_a_directory_without_a_manifest() {
        let project = tempdir().expect("temp dir");
        let error = run_with_path(project.path(), &[], None).expect_err("no language to check");
        assert!(matches!(error, DoctorError::NoLanguageDetected { .. }));
    }

    #[test]
    fn rejects_a_missing_directory() {
        let project = tempdir().expect("temp dir");
        let error = run_with_path(&project.path().join("missing"), &[], None).expect_err("missing directory");
        assert!(matches!(error, DoctorError::NotADirectory { .. }));
    }

    #[cfg(unix)]
    #[test]
    fn prefers_project_tools_and_runs_them_in_the_project() {
        let project = tempdir().expect("temp dir");
        let global = tempdir().expect("temp dir");
        fs::write(project.path().join("package.json"), "{}").expect("write manifest");
        fs::write(project.path().join("tsconfig.json"), "{}").expect("write config");
        let local_tool = project.path().join("node_modules/.bin/tsc");
        write_tool(&local_tool, "test -f tsconfig.json");
        write_tool(&global.path().join("tsc"), "exit 1");

        let report = run_with_path(project.path(), &[], Some(global.path().as_os_str())).expect("doctor should report");

        let typescript = &report.languages[0];
        let tsc = typescript
            .tools
            .iter()
            .find(|tool| tool.name == "tsc")
            .expect("tsc entry");
        assert_eq!(tsc.path.as_deref(), Some(local_tool.as_path()));
        assert_eq!(typescript.checks[0].outcome, CheckOutcome::Passed);
        assert!(report.is_healthy());
    }

    #[cfg(unix)]
    #[test]
    fn the_python_syntax_check_runs_no_code_of_the_project() {
        let project = tempdir().expect("temp dir");
        fs::write(
            project.path().join("ast.py"),
            "raise SystemExit(\"the project code ran\")\n",
        )
        .expect("write module");
        let search_path = std::env::var_os("PATH");
        let python = find_tool(project.path(), "python3", search_path.as_deref()).expect("python3 is on PATH");
        let tools = [ToolStatus {
            name: "python3".to_string(),
            path: Some(python),
        }];
        let checks = language_checks(Language::Python);
        let check = &checks[0];
        assert_eq!(check.tool, "python3");

        assert_eq!(run_check(project.path(), check, &tools), CheckOutcome::Passed);

        fs::write(project.path().join("broken.py"), "def f(:\n").expect("write module");
        let outcome = run_check(project.path(), check, &tools);
        assert!(
            matches!(&outcome, CheckOutcome::Failed { output } if output.contains("broken.py")),
            "{outcome:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn reports_the_output_of_a_failing_check() {
        let project = tempdir().expect("temp dir");
        let global = tempdir().expect("temp dir");
        fs::write(project.path().join("Cargo.toml"), "").expect("write manifest");
        write_tool(&global.path().join("cargo"), "echo broken >&2; exit 1");

        let report = run_with_path(project.path(), &[], Some(global.path().as_os_str())).expect("doctor should report");

        assert_eq!(report.checks_run(), 2);
        assert_eq!(report.checks_failed(), 2);
        assert_eq!(
            report.languages[0].checks[0].outcome,
            CheckOutcome::Failed {
                output: "broken".to_string()
            }
        );
    }
}
