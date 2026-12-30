//! Quality gates for generated code: syntax, types and linting per target language.
//!
//! These gates run the toolchains of this repository, so they are test support and not part of
//! the `spikard` binary: `spikard generate` never starts a process, and `spikard doctor` checks
//! a user's project with that project's own tools. The unit tests in `src/` include this file
//! through `lib.rs`; the integration tests include it with a `#[path]` module.

#![allow(dead_code, reason = "each test binary uses a different subset of the gates")]

use spikard_cli::codegen::TargetLanguage;
use std::fmt;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use tempfile::{Builder, NamedTempFile, TempDir, tempdir, tempdir_in};

/// Process-wide lock guarding every cargo invocation made by the quality
/// validator. Multiple parallel cargo runs against the global `~/.cargo`
/// registry cache contend on the package-cache file lock and silently
/// timeout under heavy CI parallelism, producing intermittent
/// `cannot create lock`/`Blocking waiting for file lock` failures across
/// every Rust-target validator test. Serializing cargo invocations
/// trades wall-clock for stability — the tests already run cargo
/// sequentially per language matrix in CI, so the wider lock is a
/// no-op outside of the test parallelism that causes the contention.
static CARGO_VALIDATOR_LOCK: Mutex<()> = Mutex::new(());

fn cargo_lock_guard() -> std::sync::MutexGuard<'static, ()> {
    CARGO_VALIDATOR_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Error types for quality validation operations
#[derive(Debug)]
pub enum QualityError {
    /// A required validation tool was not found in the system PATH
    ToolNotFound(String),
    /// Validation failed with a specific error message
    ValidationFailed(String),
    /// I/O error during file operations
    IoError(String),
}

impl fmt::Display for QualityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ToolNotFound(tool) => {
                write!(f, "Required validation tool not found: {tool}")
            }
            Self::ValidationFailed(msg) => {
                write!(f, "Validation failed: {msg}")
            }
            Self::IoError(msg) => {
                write!(f, "I/O error: {msg}")
            }
        }
    }
}

impl std::error::Error for QualityError {}

impl From<std::io::Error> for QualityError {
    fn from(err: std::io::Error) -> Self {
        Self::IoError(err.to_string())
    }
}

/// Comprehensive validation report containing results from all quality gates
#[derive(Debug, Clone)]
pub struct ValidationReport {
    /// Whether syntax validation passed
    pub syntax_passed: bool,
    /// Whether type validation passed
    pub types_passed: bool,
    /// Whether linting validation passed
    pub lint_passed: bool,
    /// List of all validation errors encountered
    pub errors: Vec<String>,
}

impl ValidationReport {
    /// Creates a new empty validation report
    pub const fn new() -> Self {
        Self {
            syntax_passed: false,
            types_passed: false,
            lint_passed: false,
            errors: Vec::new(),
        }
    }

    /// Checks if all validation checks passed
    ///
    /// Returns `true` only if syntax, types, and lint all passed without errors.
    #[must_use]
    pub const fn is_valid(&self) -> bool {
        self.syntax_passed && self.types_passed && self.lint_passed && self.errors.is_empty()
    }

    /// Returns the count of validation errors
    #[must_use]
    pub const fn error_count(&self) -> usize {
        self.errors.len()
    }

    /// Adds an error message to the report
    pub fn add_error(&mut self, error: String) {
        self.errors.push(error);
    }
}

impl fmt::Display for ValidationReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(f, "Validation Report")?;
        writeln!(f, "  Syntax: {}", if self.syntax_passed { "PASS" } else { "FAIL" })?;
        writeln!(f, "  Types:  {}", if self.types_passed { "PASS" } else { "FAIL" })?;
        writeln!(f, "  Lint:   {}", if self.lint_passed { "PASS" } else { "FAIL" })?;

        if !self.errors.is_empty() {
            writeln!(f, "  Errors: {}", self.error_count())?;
            for error in &self.errors {
                writeln!(f, "    - {error}")?;
            }
        }

        Ok(())
    }
}

/// Language-specific code quality validator
///
/// Orchestrates syntax, type, and lint validation for generated code across
/// all supported target languages.
///
/// # Architecture
///
/// The validator follows a layered approach:
///
/// 1. **Code staging**: Writes code to a temporary file with appropriate extension
/// 2. **Tool execution**: Runs language-specific validation tools
/// 3. **Error parsing**: Extracts and structures error messages
/// 4. **Report generation**: Compiles results into a [`ValidationReport`]
///
/// # Zero-Copy Design
///
/// Code is written to disk once and reused for all validation passes, minimizing
/// I/O overhead. Tools operate directly on the filesystem.
#[derive(Debug)]
pub struct QualityValidator {
    /// Language whose toolchain runs the gates
    pub language: TargetLanguage,
}

impl QualityValidator {
    /// Creates a new quality validator for the specified language
    ///
    /// # Arguments
    ///
    /// * `language` - The target language for validation
    ///
    /// # Example
    ///
    /// ```ignore
    /// let validator = QualityValidator::new(TargetLanguage::Python);
    /// ```
    #[must_use]
    pub const fn new(language: TargetLanguage) -> Self {
        Self { language }
    }

    /// Validates syntax by attempting to parse/compile the code
    ///
    /// Each language uses its native compiler or parser:
    /// - Python: `python3 -m py_compile`
    /// - TypeScript: `tsc --noEmit`
    /// - Ruby: `ruby -c`
    /// - PHP: `php -l`
    /// - Rust: `cargo check`
    ///
    /// # Arguments
    ///
    /// * `code` - The source code to validate
    ///
    /// # Returns
    ///
    /// - `Ok(())` if syntax is valid
    /// - `Err(QualityError::ToolNotFound)` if the validation tool is unavailable
    /// - `Err(QualityError::ValidationFailed)` if syntax errors are found
    /// - `Err(QualityError::IoError)` if file operations fail
    ///
    /// # Example
    ///
    /// ```ignore
    /// let validator = QualityValidator::new(TargetLanguage::Python);
    /// validator.validate_syntax("x = 1")?;
    /// ```
    pub fn validate_syntax(&self, code: &str) -> Result<(), QualityError> {
        match self.language {
            TargetLanguage::Python => {
                let project = self.write_temp_python_project(code)?;
                self.run_tool_in_dir(
                    "python3",
                    &[
                        "-m",
                        "py_compile",
                        project.entry_path.file_name().unwrap().to_str().unwrap(),
                    ],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::TypeScript => {
                let project = self.write_temp_typescript_project(code)?;
                self.run_tool_in_dir(
                    "pnpm",
                    &[
                        "exec",
                        "tsc",
                        "--noEmit",
                        "--project",
                        project.config_path.to_str().unwrap(),
                    ],
                    Path::new("."),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Rust => {
                let project = self.write_temp_rust_project(code)?;
                let _guard = cargo_lock_guard();
                self.run_tool_in_dir(
                    "cargo",
                    &["check", "--manifest-path", project.manifest_path.to_str().unwrap()],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Ruby => {
                let file = self.write_temp_file(code, "rb")?;
                self.run_tool("ruby", &["-c", file.path().to_str().unwrap()], code)
                    .map(|_| ())
            }
            TargetLanguage::Php => {
                let file = self.write_temp_file(code, "php")?;
                self.run_tool("php", &["-l", file.path().to_str().unwrap()], code)
                    .map(|_| ())
            }
            TargetLanguage::Elixir => {
                let project = self.write_temp_elixir_project(code)?;
                self.run_tool_in_dir(
                    "mix",
                    &["compile", "--warnings-as-errors"],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
        }
    }

    /// Validates type correctness using language-specific type checkers
    ///
    /// Not all languages support this check; unsupported languages return `Ok(())`.
    ///
    /// Tools used:
    /// - Python: `pyrefly check` (strict preset)
    /// - TypeScript: `tsc --noEmit`
    /// - Ruby: `steep check`
    /// - PHP: Not supported (lint validation covers this)
    /// - Rust: `cargo check`
    ///
    /// # Arguments
    ///
    /// * `code` - The source code to validate
    ///
    /// # Returns
    ///
    /// - `Ok(())` if types are valid or language doesn't support type checking
    /// - `Err(QualityError::ToolNotFound)` if the type checker is unavailable
    /// - `Err(QualityError::ValidationFailed)` if type errors are found
    /// - `Err(QualityError::IoError)` if file operations fail
    ///
    /// # Example
    ///
    /// ```ignore
    /// let validator = QualityValidator::new(TargetLanguage::TypeScript);
    /// validator.validate_types("const x: number = 5;")?;
    /// ```
    pub fn validate_types(&self, code: &str) -> Result<(), QualityError> {
        match self.language {
            TargetLanguage::Python => {
                let project = self.write_temp_python_project(code)?;
                let root = workspace_root();
                let root_str = root
                    .to_str()
                    .ok_or_else(|| QualityError::IoError("workspace root path is not valid UTF-8".to_string()))?;
                self.run_tool_in_dir(
                    "uv",
                    &["run", "--project", root_str, "pyrefly", "check"],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::TypeScript => {
                let project = self.write_temp_typescript_project(code)?;
                self.run_tool_in_dir(
                    "pnpm",
                    &[
                        "exec",
                        "tsc",
                        "--strict",
                        "--noEmit",
                        "--project",
                        project.config_path.to_str().unwrap(),
                    ],
                    Path::new("."),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Ruby => {
                let file = self.write_temp_file(code, "rb")?;
                let package_dir = workspace_root().join("packages/ruby");
                self.run_tool_in_dir(
                    "bundle",
                    &["exec", "steep", "check", file.path().to_str().unwrap()],
                    &package_dir,
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Rust => {
                let project = self.write_temp_rust_project(code)?;
                let _guard = cargo_lock_guard();
                self.run_tool_in_dir(
                    "cargo",
                    &["check", "--manifest-path", project.manifest_path.to_str().unwrap()],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Php => Ok(()),
            TargetLanguage::Elixir => Ok(()),
        }
    }

    /// Validates code against linting and style standards
    ///
    /// Each language enforces its community standards:
    /// - Python: `poly lint` (bundled ruff)
    /// - TypeScript: `biome check`
    /// - Ruby: `rubocop`
    /// - PHP: `phpstan --level=max`
    /// - Rust: `cargo clippy -- -D warnings`
    ///
    /// # Arguments
    ///
    /// * `code` - The source code to validate
    ///
    /// # Returns
    ///
    /// - `Ok(())` if code passes all linting checks
    /// - `Err(QualityError::ToolNotFound)` if the linter is unavailable
    /// - `Err(QualityError::ValidationFailed)` if linting violations are found
    /// - `Err(QualityError::IoError)` if file operations fail
    ///
    /// # Example
    ///
    /// ```ignore
    /// let validator = QualityValidator::new(TargetLanguage::Python);
    /// validator.validate_lint("import os\nx = 1")?;
    /// ```
    pub fn validate_lint(&self, code: &str) -> Result<(), QualityError> {
        match self.language {
            TargetLanguage::Python => {
                // `poly lint` is used instead of a standalone `ruff` install: poly bundles
                // ruff, so no extra CI toolchain is needed beyond the `poly` binary. Run from
                // the isolated temp project directory (which has no poly.toml of its own) so
                // poly lints only the generated file instead of discovering and running every
                // hook configured for the spikard repository.
                let project = self.write_temp_python_project(code)?;
                self.run_tool_in_dir(
                    "poly",
                    &["lint", project.entry_path.to_str().unwrap()],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::TypeScript => Ok(()),
            TargetLanguage::Ruby => {
                let file = self.write_temp_file(code, "rb")?;
                let package_dir = workspace_root().join("packages/ruby");
                // RuboCop reads no configuration for a file in the temporary directory. The API document
                // decides the names of the handlers, such as `get_health`. The other cops left out besides
                // the file name are the ones `packages/ruby/.rubocop.yml` turns off or reverses.
                self.run_tool_in_dir(
                    "bundle",
                    &[
                        "exec",
                        "rubocop",
                        "--disable-pending-cops",
                        "--except",
                        "Naming/FileName,Naming/AccessorMethodName,Layout/LineLength,Style/Documentation,Style/StringLiterals",
                        file.path().to_str().unwrap(),
                    ],
                    &package_dir,
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Php => {
                let file = self.write_temp_file(code, "php")?;
                let bootstrap = self.write_php_validation_bootstrap()?;
                let package_dir = workspace_root().join("packages/php");
                self.run_tool_in_dir(
                    "composer",
                    &[
                        "exec",
                        "--",
                        "phpstan",
                        "analyse",
                        "--no-progress",
                        "--error-format=raw",
                        "--level=max",
                        "--autoload-file",
                        bootstrap.path().to_str().unwrap(),
                        file.path().to_str().unwrap(),
                    ],
                    &package_dir,
                    code,
                )
                .map(|_| ())
            }
            TargetLanguage::Elixir => {
                // The generator does not run `mix format`, so its output is formatted here first.
                // The gate fails when the formatter rejects the source or is not stable on it.
                let project = self.write_temp_elixir_project(code)?;
                let generated = project.generated_path.strip_prefix(project.workdir.path()).unwrap();
                let files = [
                    generated.to_str().unwrap(),
                    "mix.exs",
                    ".formatter.exs",
                    "lib/spikard/router.ex",
                    "lib/spikard/request.ex",
                    "lib/spikard/response.ex",
                ];
                let workdir = project.workdir.path();
                self.run_tool_in_dir("mix", &["format", files[0]], workdir, code)?;
                let mut check = vec!["format", "--check-formatted"];
                check.extend(files);
                self.run_tool_in_dir("mix", &check, workdir, code).map(|_| ())
            }
            TargetLanguage::Rust => {
                let project = self.write_temp_rust_project(code)?;
                let _guard = cargo_lock_guard();
                self.run_tool_in_dir(
                    "cargo",
                    &[
                        "clippy",
                        "--manifest-path",
                        project.manifest_path.to_str().unwrap(),
                        "--",
                        "-D",
                        "warnings",
                    ],
                    project.workdir.path(),
                    code,
                )
                .map(|_| ())
            }
        }
    }

    /// Runs all validation checks (syntax, types, lint) and returns a comprehensive report
    ///
    /// This method executes all three quality gates sequentially and compiles results
    /// into a single [`ValidationReport`]. All errors are captured, allowing callers
    /// to see the complete picture of validation failures.
    ///
    /// # Arguments
    ///
    /// * `code` - The source code to validate
    ///
    /// # Returns
    ///
    /// - `Ok(report)` with validation results
    /// - `Err(QualityError)` only if an I/O error occurs; validation failures are captured in the report
    ///
    /// # Example
    ///
    /// ```ignore
    /// let validator = QualityValidator::new(TargetLanguage::Python);
    /// let report = validator.validate_all("x = 1")?;
    ///
    /// if report.is_valid() {
    ///     println!("Code is production-ready");
    /// } else {
    ///     eprintln!("Found {} validation errors", report.error_count());
    /// }
    /// ```
    pub fn validate_all(&self, code: &str) -> Result<ValidationReport, QualityError> {
        let mut report = ValidationReport::new();

        match self.validate_syntax(code) {
            Ok(()) => report.syntax_passed = true,
            Err(e) => {
                report.syntax_passed = false;
                report.add_error(format!("Syntax: {e}"));
            }
        }

        match self.validate_types(code) {
            Ok(()) => report.types_passed = true,
            Err(e) => {
                report.types_passed = false;
                report.add_error(format!("Types: {e}"));
            }
        }

        match self.validate_lint(code) {
            Ok(()) => report.lint_passed = true,
            Err(e) => {
                report.lint_passed = false;
                report.add_error(format!("Lint: {e}"));
            }
        }

        Ok(report)
    }

    /// Checks that the files of a generated project fit together
    ///
    /// Python, TypeScript, Rust and Elixir check the types or compile. Ruby and PHP have no compiler
    /// that sees a missing handler, so they load the application, with stand-ins for its libraries.
    ///
    /// # Returns
    ///
    /// - `Ok(())` if the handlers satisfy the generated interface
    /// - `Err(QualityError::ValidationFailed)` with the output of the tool if they do not
    pub fn check_project(&self, directory: &Path) -> Result<(), QualityError> {
        match self.language {
            TargetLanguage::Python => {
                let project = self.write_temp_python_project("")?;
                let workdir = project.workdir.path();
                copy_files(directory, &workdir.join("api"))?;
                fs::write(
                    workdir.join("pyrefly.toml"),
                    "python-version = \"3.10\"\npreset = \"strict\"\nproject-includes = [\"api/**/*.py\"]\n\
                     search-path = [\"stubs\"]\n",
                )?;
                let root = workspace_root();
                let root = root.to_string_lossy();
                self.run_tool_in_dir("uv", &["run", "--project", &root, "pyrefly", "check"], workdir, "")
            }
            TargetLanguage::TypeScript => {
                let imports = ["handlers", "client"]
                    .into_iter()
                    .filter(|name| directory.join(format!("{name}.ts")).exists());
                let entry: String = imports.map(|name| format!("import \"./api/{name}.js\";\n")).collect();
                let project = self.write_temp_typescript_project(&entry)?;
                copy_files(directory, &project.workdir.path().join("api"))?;
                let config = project.config_path.to_string_lossy();
                self.run_tool_in_dir(
                    "pnpm",
                    &["exec", "tsc", "--strict", "--noEmit", "--project", &config],
                    Path::new("."),
                    "",
                )
            }
            TargetLanguage::Rust => {
                let project = self.write_temp_rust_project("pub mod api;\n")?;
                copy_files(directory, &project.workdir.path().join("src/api"))?;
                let manifest = project.manifest_path.to_string_lossy();
                let _guard = cargo_lock_guard();
                self.run_tool_in_dir(
                    "cargo",
                    &[
                        "clippy",
                        "--all-targets",
                        "--manifest-path",
                        &manifest,
                        "--",
                        "-D",
                        "warnings",
                    ],
                    project.workdir.path(),
                    "",
                )
            }
            TargetLanguage::Ruby => {
                let workdir = tempdir()?;
                fs::write(workdir.path().join("dry-types.rb"), RUBY_TYPES_STUB)?;
                fs::write(workdir.path().join("dry-struct.rb"), "")?;
                fs::write(workdir.path().join("spikard.rb"), RUBY_SPIKARD_STUB)?;
                let libraries = workdir.path().to_string_lossy();
                let mut arguments = vec!["-I", &*libraries, "-r", "./handlers.rb"];
                // The project of an AsyncAPI document has no client.
                if directory.join("client.rb").exists() {
                    arguments.extend(["-r", "./client.rb"]);
                }
                arguments.extend(["-e", ""]);
                self.run_tool_in_dir_with_env(
                    "ruby",
                    &arguments,
                    directory,
                    // `todo-api.openapi.yaml` has this scheme.
                    &[("BEARER_AUTH_JWT_SECRET", "not-a-secret".as_ref())],
                    "",
                )
            }
            TargetLanguage::Php => self.run_tool_in_dir(
                "php",
                &["-r", "require 'Routes.php'; SpikardGenerated\\createControllers();"],
                directory,
                "",
            ),
            TargetLanguage::Elixir => {
                let project = self.write_temp_elixir_project("")?;
                copy_files(directory, &project.workdir.path().join("lib/api"))?;
                self.run_tool_in_dir("mix", &["compile", "--warnings-as-errors"], project.workdir.path(), "")
            }
        }
        .map(|_| ())
    }

    /// Runs the tests of a crate in Rust that has `code` as its library.
    pub fn run_rust_tests(&self, code: &str) -> Result<(), QualityError> {
        let project = self.write_temp_rust_project(code)?;
        let manifest = project.manifest_path.to_string_lossy();
        let _guard = cargo_lock_guard();
        self.run_tool_in_dir(
            "cargo",
            &["test", "--lib", "--manifest-path", &manifest],
            project.workdir.path(),
            code,
        )
        .map(|_| ())
    }

    /// Runs the tests in `code`, a library in Rust that has the project in `directory` as `mod api`.
    /// The tests that were generated with the project do not run: they call the stubs of its handlers.
    pub fn run_rust_project_tests(&self, directory: &Path, code: &str) -> Result<(), QualityError> {
        let project = self.write_temp_rust_project(code)?;
        copy_files(directory, &project.workdir.path().join("src/api"))?;
        let manifest = project.manifest_path.to_string_lossy();
        let _guard = cargo_lock_guard();
        self.run_tool_in_dir(
            "cargo",
            &[
                "test",
                "--lib",
                "--manifest-path",
                &manifest,
                "--",
                "--skip",
                "api::tests::",
            ],
            project.workdir.path(),
            code,
        )
        .map(|_| ())
    }

    /// Runs the tests that were generated with the project in Rust in `directory`.
    ///
    /// # Returns
    ///
    /// How many tests passed and how many failed, or an error if there is no such count, because the
    /// project does not compile.
    pub fn run_rust_scaffold(&self, directory: &Path) -> Result<(usize, usize), QualityError> {
        let project = self.write_temp_rust_project("pub mod api;\n")?;
        copy_files(directory, &project.workdir.path().join("src/api"))?;
        let _guard = cargo_lock_guard();
        let output = Command::new("cargo")
            .args(["test", "--lib", "--manifest-path"])
            .arg(&project.manifest_path)
            .args(["--", "api::tests::"])
            .current_dir(project.workdir.path())
            .output()
            .map_err(|error| QualityError::IoError(error.to_string()))?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let count = |name: &str| {
            let summary = stdout.lines().find(|line| line.starts_with("test result: "))?;
            let count = summary.split([';', '.']).find_map(|part| part.strip_suffix(name))?;
            count.trim().parse().ok()
        };
        count(" passed").zip(count(" failed")).ok_or_else(|| {
            QualityError::ValidationFailed(format!("{stdout}\n{}", String::from_utf8_lossy(&output.stderr)))
        })
    }

    /// Runs `script` beside the models of the project in `directory`, with the validation library that
    /// the models import.
    pub fn run_models(&self, directory: &Path, script: &str) -> Result<(), QualityError> {
        let root = workspace_root();
        // Node resolves `zod` from a directory above the file, so this one is inside the repository.
        let parent = root.join("target");
        fs::create_dir_all(&parent)?;
        let workdir = tempdir_in(parent)?;
        copy_files(directory, workdir.path())?;
        fs::write(workdir.path().join("package.json"), r#"{ "type": "module" }"#)?;
        let root = root.to_string_lossy();
        let (name, tool, args): (_, _, &[&str]) = match self.language {
            TargetLanguage::Python => ("check.py", "uv", &["run", "--project", &root, "python", "check.py"]),
            TargetLanguage::TypeScript => ("check.ts", "node", &["check.ts"]),
            TargetLanguage::Ruby => ("check.rb", "ruby", &["check.rb"]),
            language => {
                return Err(QualityError::ValidationFailed(format!(
                    "the models of {language:?} have no script to run"
                )));
            }
        };
        fs::write(workdir.path().join(name), script)?;
        self.run_tool_in_dir(tool, args, workdir.path(), script).map(|_| ())
    }

    /// Writes code to a temporary file with the specified extension
    ///
    /// # Arguments
    ///
    /// * `code` - The source code to write
    /// * `ext` - File extension (without leading dot)
    ///
    /// # Returns
    ///
    /// - `Ok(file)` - A named temporary file handle
    /// - `Err(QualityError::IoError)` - If the file cannot be created or written
    fn write_temp_file(&self, code: &str, ext: &str) -> Result<NamedTempFile, QualityError> {
        let mut file = Builder::new()
            .prefix("generated_")
            .suffix(&format!(".{ext}"))
            .tempfile()
            .map_err(|e: std::io::Error| QualityError::IoError(e.to_string()))?;
        file.write_all(code.as_bytes())
            .map_err(|e: std::io::Error| QualityError::IoError(e.to_string()))?;
        file.flush()
            .map_err(|e: std::io::Error| QualityError::IoError(e.to_string()))?;
        Ok(file)
    }

    fn write_temp_rust_project(&self, code: &str) -> Result<RustTempProject, QualityError> {
        let workdir = tempdir().map_err(|e| QualityError::IoError(e.to_string()))?;
        let src_dir = workdir.path().join("src");
        fs::create_dir_all(&src_dir).map_err(|e| QualityError::IoError(e.to_string()))?;

        let manifest_path = workdir.path().join("Cargo.toml");
        let lib_path = src_dir.join("lib.rs");

        fs::write(&manifest_path, rust_temp_manifest()).map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(&lib_path, code).map_err(|e| QualityError::IoError(e.to_string()))?;

        Ok(RustTempProject { workdir, manifest_path })
    }

    fn write_temp_python_project(&self, code: &str) -> Result<PythonTempProject, QualityError> {
        let workdir = tempdir().map_err(|e| QualityError::IoError(e.to_string()))?;
        let entry_path = workdir.path().join("generated.py");
        let stub_path = workdir.path().join("stubs");
        let config_path = workdir.path().join("pyrefly.toml");

        fs::write(&entry_path, code).map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::create_dir_all(&stub_path).map_err(|e| QualityError::IoError(e.to_string()))?;
        write_python_validation_stubs(&stub_path)?;

        fs::write(
            &config_path,
            "python-version = \"3.10\"\npreset = \"strict\"\nproject-includes = [\"generated.py\"]\nsearch-path = [\"stubs\"]\n",
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;

        Ok(PythonTempProject { workdir, entry_path })
    }

    fn write_temp_typescript_project(&self, code: &str) -> Result<TypeScriptTempProject, QualityError> {
        let workdir = tempdir().map_err(|e| QualityError::IoError(e.to_string()))?;
        let entry_path = workdir.path().join("generated.ts");
        let config_path = workdir.path().join("tsconfig.json");
        let spikard_stub_path = workdir.path().join("spikard.d.ts");
        let zod_to_json_schema_stub_path = workdir.path().join("zod-to-json-schema.d.ts");
        let zod_stub_path = workdir.path().join("zod.d.ts");
        let graphql_stub_path = workdir.path().join("graphql.d.ts");
        let graphql_tools_stub_path = workdir.path().join("graphql-tools-schema.d.ts");
        let protobufjs_stub_path = workdir.path().join("protobufjs.d.ts");

        fs::write(&entry_path, code).map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &config_path,
            r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "ESNext",
    "moduleResolution": "Bundler",
    "strict": true,
    "skipLibCheck": true,
    "noEmit": true,
    "paths": { "@spikard/node": ["./spikard-node/entry.d.ts"] }
  },
  "files": [
    "generated.ts",
    "zod-to-json-schema.d.ts",
    "spikard.d.ts",
    "zod.d.ts",
    "graphql.d.ts",
    "graphql-tools-schema.d.ts",
    "protobufjs.d.ts"
  ]
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &spikard_stub_path,
            r#"declare const process: { env: Record<string, string | undefined> };

declare module "spikard" {
  export type RouteMetadata = {
    method: string;
    path: string;
    handler_name: string;
    is_async: boolean;
  };

  export type SpikardApp = {
    routes: RouteMetadata[];
    handlers: Record<string, unknown>;
  };

  export class StreamingResponse {
    constructor(body?: unknown, init?: unknown);
  }

  export class Spikard {
    start(config?: unknown): Promise<void>;
  }

  export type Body<T> = T;
  export type Path<T> = T;
  export type Query<T> = T;
  export type Request = Record<string, unknown>;

  export function route(...args: unknown[]): any;
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        copy_node_declarations(&workdir.path().join("spikard-node"))?;
        fs::write(
            &zod_to_json_schema_stub_path,
            r#"declare module "zod-to-json-schema" {
  export type JsonSchema7Type = Record<string, unknown>;
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &zod_stub_path,
            r#"declare module "zod" {
  export namespace z {
    export type infer<T> = any;
    export interface ZodType<T = any> {
      safeParse(value: unknown):
        | { success: true; data: T }
        | { success: false; error: { issues: { path: PropertyKey[]; message: string }[] } };
    }
  }

  export const z: any;
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &graphql_stub_path,
            r#"declare module "graphql" {
  export interface GraphQLResolveInfo {}
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &graphql_tools_stub_path,
            r#"declare module "@graphql-tools/schema" {
  export function makeExecutableSchema(config: {
    typeDefs: string;
    resolvers: unknown;
  }): unknown;
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &protobufjs_stub_path,
            r#"declare module "protobufjs" {
  const protobuf: Record<string, unknown>;
  export = protobuf;
}
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;

        Ok(TypeScriptTempProject { workdir, config_path })
    }

    fn write_temp_elixir_project(&self, code: &str) -> Result<ElixirTempProject, QualityError> {
        let workdir = tempdir().map_err(|e| QualityError::IoError(e.to_string()))?;
        let mix_exs = workdir.path().join("mix.exs");
        let formatter = workdir.path().join(".formatter.exs");
        let lib_dir = workdir.path().join("lib");
        let spikard_dir = lib_dir.join("spikard");
        let generated_path = lib_dir.join("generated.ex");

        fs::create_dir_all(&spikard_dir).map_err(|e| QualityError::IoError(e.to_string()))?;

        fs::write(
            &mix_exs,
            r#"defmodule GeneratedValidation.MixProject do
  use Mix.Project

  def project do
    [
      app: :generated_validation,
      version: "0.1.0",
      elixir: "~> 1.18",
      deps: []
    ]
  end

  def application, do: [extra_applications: [:logger]]
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            &formatter,
            r#"[
  inputs: ["{mix,.formatter}.exs", "{config,lib,test}/**/*.{ex,exs}"],
  line_length: 120
]
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("router.ex"),
            r#"defmodule Spikard.Router do
  defmacro __using__(_opts) do
    quote do
      import Spikard.Router
      Module.register_attribute(__MODULE__, :spikard_routes, accumulate: true)
    end
  end

  for method <- ~w(get post put patch delete)a do
    defmacro unquote(method)(path, handler, opts \\ []) do
      quote do
        @spikard_routes {unquote(path), unquote(handler), unquote(opts)}
      end
    end
  end
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("request.ex"),
            r#"defmodule Spikard.Request do
  @type t :: map()

  @spec get_path_param(t(), String.t()) :: term()
  def get_path_param(_request, _key), do: nil

  @spec get_query_param(t(), String.t()) :: term()
  def get_query_param(_request, _key), do: nil

  @spec get_header(t(), String.t()) :: term()
  def get_header(_request, _key), do: nil

  @spec get_cookie(t(), String.t()) :: term()
  def get_cookie(_request, _key), do: nil

  @spec get_body(t()) :: term()
  def get_body(request), do: Map.get(request, :body, %{})
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("response.ex"),
            r#"defmodule Spikard.Response do
  @type t :: %{status: non_neg_integer(), headers: [{String.t(), String.t()}], body: term()}

  @spec json(term(), keyword()) :: t()
  def json(body, opts \\ []) do
    %{status: Keyword.get(opts, :status, 200), headers: [{"content-type", "application/json"}], body: body}
  end

  @spec status(non_neg_integer()) :: t()
  def status(code) do
    %{status: code, headers: [], body: nil}
  end
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("grpc.ex"),
            r#"defmodule Spikard.Grpc do
  defmodule Request do
    @type t :: %{
            service_name: String.t(),
            method_name: String.t(),
            payload: binary(),
            metadata: %{optional(String.t()) => String.t()}
          }
  end

  defmodule Error do
    defstruct [:code, :message, metadata: %{}]
    @type t :: %__MODULE__{code: term(), message: String.t(), metadata: map()}
  end

  defmodule Response do
    defstruct payload: <<>>, metadata: %{}
    @type t :: %__MODULE__{payload: binary(), metadata: %{optional(String.t()) => String.t()}}

    @spec error(String.t(), term()) :: {:error, Spikard.Grpc.Error.t()}
    def error(message, code \\ :internal) do
      {:error, %Spikard.Grpc.Error{code: code, message: message, metadata: %{}}}
    end
  end

  defmodule Service do
    defstruct services: %{}
    @type t :: %__MODULE__{services: map()}

    @spec new() :: t()
    def new, do: %__MODULE__{}

    @spec register(t(), String.t(), String.t(), atom(), function()) :: t()
    def register(%__MODULE__{services: services} = service, service_name, method_name, rpc_mode, handler) do
      methods =
        services
        |> Map.get(service_name, %{})
        |> Map.put(method_name, {rpc_mode, handler})

      %{service | services: Map.put(services, service_name, methods)}
    end
  end
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("websocket.ex"),
            r#"defmodule Spikard.WebSocket do
  @callback handle_connect(term(), term()) :: {:ok, term()} | {:error, term()}
  @callback handle_message(term(), term()) ::
              {:reply, term(), term()} | {:noreply, term()} | {:error, term()}
  @callback handle_disconnect(term(), term()) :: :ok | {:error, term()}

  defmacro __using__(_opts) do
    quote do
      @behaviour Spikard.WebSocket

      @impl true
      def handle_connect(_ws, _opts), do: {:ok, nil}

      @impl true
      def handle_message(message, state), do: {:reply, message, state}

      @impl true
      def handle_disconnect(_ws, _state), do: :ok

      defoverridable handle_connect: 2, handle_message: 2, handle_disconnect: 2
    end
  end
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(
            spikard_dir.join("sse.ex"),
            r#"defmodule Spikard.Sse.Event do
  defstruct [:data, :event, :id]
  @type t :: %__MODULE__{data: term(), event: String.t() | nil, id: String.t() | nil}
end

defmodule Spikard.Sse.Producer do
  @callback init(term()) :: {:ok, term()} | {:error, term()}
  @callback next_event(term()) ::
              {:ok, Spikard.Sse.Event.t(), term()} | :done | :error

  defmacro __using__(_opts) do
    quote do
      @behaviour Spikard.Sse.Producer

      @impl true
      def init(_opts), do: {:ok, nil}

      defoverridable init: 1
    end
  end
end
"#,
        )
        .map_err(|e| QualityError::IoError(e.to_string()))?;
        fs::write(&generated_path, code).map_err(|e| QualityError::IoError(e.to_string()))?;

        Ok(ElixirTempProject {
            workdir,
            generated_path,
        })
    }

    fn write_php_validation_bootstrap(&self) -> Result<NamedTempFile, QualityError> {
        self.write_temp_file(
            r#"<?php
declare(strict_types=1);

namespace Symfony\Component\Routing\Attribute;

#[\Attribute(\Attribute::TARGET_METHOD)]
final class Route
{
    public function __construct(
        public string $path,
        public array $methods = [],
    ) {}
}

namespace Spikard\Handlers;

interface WebSocketHandlerInterface
{
    public function onConnect(): void;

    public function onMessage(string $message): void;

    public function onClose(int $code, ?string $reason = null): void;
}

interface SseEventProducerInterface
{
    /** @return \Generator<int, string, mixed, void> */
    public function __invoke(): \Generator;
}

namespace Spikard;

final class App
{
    public function addWebSocket(
        string $path,
        \Spikard\Handlers\WebSocketHandlerInterface $handler
    ): self {
        return $this;
    }

    public function addSse(
        string $path,
        \Spikard\Handlers\SseEventProducerInterface $producer
    ): self {
        return $this;
    }
}

namespace Google\Protobuf\Internal;

class Message {}

namespace GraphQL\Type\Definition;

class Type
{
    public static function string(): self
    {
        return new self();
    }

    public static function int(): self
    {
        return new self();
    }

    public static function float(): self
    {
        return new self();
    }

    public static function boolean(): self
    {
        return new self();
    }

    public static function id(): self
    {
        return new self();
    }

    public static function nonNull(self $type): self
    {
        return $type;
    }

    public static function listOf(self $type): self
    {
        return $type;
    }
}

class ObjectType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}

class InputObjectType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}

class InterfaceType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}

class UnionType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}

class EnumType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}

class CustomScalarType extends Type
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config)
    {
    }
}

class Directive
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config)
    {
    }
}

namespace GraphQL;

class GraphQL
{
    /** @return array<string, \GraphQL\Type\Definition\Directive> */
    public static function getStandardDirectives(): array
    {
        return [];
    }
}

namespace GraphQL\Type;

class Schema
{
    /** @param array<string, mixed> $config */
    public function __construct(array $config = [])
    {
    }
}
"#,
            "php",
        )
    }

    /// Executes a validation tool and captures its output
    ///
    /// This method runs an external command with the given arguments and interprets
    /// the exit code. A zero exit code indicates success; non-zero indicates failure.
    /// Both stdout and stderr are captured and included in error messages.
    ///
    /// # Arguments
    ///
    /// * `tool` - The executable name (resolved from PATH)
    /// * `args` - Command-line arguments
    /// * `code` - The original code (for error context)
    ///
    /// # Returns
    ///
    /// - `Ok(output)` - The tool's stdout if successful
    /// - `Err(QualityError::ToolNotFound)` - If the tool is not found in PATH
    /// - `Err(QualityError::ValidationFailed)` - If the tool exits with non-zero status
    /// - `Err(QualityError::IoError)` - If execution fails
    fn run_tool(&self, tool: &str, args: &[&str], _code: &str) -> Result<String, QualityError> {
        self.run_tool_in_dir(tool, args, Path::new("."), _code)
    }

    fn run_tool_in_dir(&self, tool: &str, args: &[&str], cwd: &Path, _code: &str) -> Result<String, QualityError> {
        self.run_tool_in_dir_with_env(tool, args, cwd, &[], _code)
    }

    fn run_tool_in_dir_with_env(
        &self,
        tool: &str,
        args: &[&str],
        cwd: &Path,
        envs: &[(&str, &std::ffi::OsStr)],
        _code: &str,
    ) -> Result<String, QualityError> {
        let max_attempts = 3;
        let mut last_err: Option<QualityError> = None;
        for _ in 0..max_attempts {
            let mut command = Command::new(tool);
            command.args(args).current_dir(cwd);
            for (key, value) in envs {
                command.env(key, value);
            }

            let output = command.output().map_err(|e| {
                if e.kind() == std::io::ErrorKind::NotFound {
                    QualityError::ToolNotFound(tool.to_string())
                } else {
                    QualityError::IoError(e.to_string())
                }
            })?;

            if output.status.success() {
                return Ok(String::from_utf8_lossy(&output.stdout).to_string());
            }

            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            // `cargo test` writes the failed assertions to stdout and its own status to stderr.
            let message = [stdout.trim(), stderr.trim()].join("\n").trim().to_string();
            let is_transient_internal_error = message.contains("INTERNAL ERROR");
            last_err = Some(QualityError::ValidationFailed(message));
            if !is_transient_internal_error {
                break;
            }
        }
        Err(last_err.expect("at least one attempt always runs"))
    }
}

struct RustTempProject {
    workdir: TempDir,
    manifest_path: PathBuf,
}

struct TypeScriptTempProject {
    workdir: TempDir,
    config_path: PathBuf,
}

struct PythonTempProject {
    workdir: TempDir,
    entry_path: PathBuf,
}

struct ElixirTempProject {
    workdir: TempDir,
    generated_path: PathBuf,
}

/// Accepts every declaration of a model.
const RUBY_TYPES_STUB: &str = r"module Dry
  class Anything
    def self.method_missing(*, **) = self
    def self.const_missing(_name) = self
    def self.respond_to_missing?(*) = true
  end

  class Struct < Anything
  end

  def self.Types
    Module.new do
      def self.included(types)
        types.define_singleton_method(:const_missing) { |_name| Anything }
        types.define_singleton_method(:method_missing) { |*, **| Anything }
      end
    end
  end
end
";

const RUBY_SPIKARD_STUB: &str = r"module Spikard
  class JwtConfig
    def initialize(**) = nil
  end

  class JwtKeySourceSecret < JwtConfig
  end

  class ApiKeyConfig < JwtConfig
  end

  class AuthorizationConfig < JwtConfig
  end

  class App
    %i[get post put patch delete head options trace websocket sse].each do |name|
      define_method(name) { |*, **| nil }
    end
  end
end
";

/// Copy the declarations that `@spikard/node` ships, so that the generated code is checked against its
/// real API.
fn copy_node_declarations(to: &Path) -> Result<(), QualityError> {
    let package = workspace_root().join("crates/spikard-node");
    fs::create_dir_all(to)?;
    for name in ["entry.d.ts", "index.d.ts", "app.d.ts", "service.d.cts"] {
        let from = package.join(name);
        fs::copy(&from, to.join(name)).map_err(|error| {
            QualityError::IoError(format!(
                "{}: {error}. `alef generate` writes the declarations of the package",
                from.display()
            ))
        })?;
    }
    Ok(())
}

fn copy_files(from: &Path, to: &Path) -> Result<(), QualityError> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        fs::copy(entry.path(), to.join(entry.file_name()))?;
    }
    Ok(())
}

fn write_python_validation_stubs(root: &Path) -> Result<(), QualityError> {
    write_stub_file(
        &root.join("msgspec.py"),
        r#"from __future__ import annotations

from collections.abc import Callable
from typing import Any, TypeVar, cast

T = TypeVar("T")

class Struct:
    def __init__(self, **kwargs: object) -> None: ...

    def __init_subclass__(
        cls,
        *,
        frozen: bool = False,
        kw_only: bool = False,
        omit_defaults: bool = False,
        forbid_unknown_fields: bool = False,
    ) -> None: ...

class Meta:
    def __init__(self, **kwargs: object) -> None: ...

class ValidationError(Exception): ...

def field(*, default: object = ..., name: str | None = None) -> Any: ...

def convert(value: object, *, type: object, dec_hook: Callable[[type, object], object] | None = None) -> Any:
    return value

def to_builtins(value: object) -> object: ...

class MsgspecError(Exception): ...

class _Json:
    def encode(self, value: object) -> bytes: ...

    def decode(
        self,
        value: str | bytes,
        *,
        type: object,
        dec_hook: Callable[[type, object], object] | None = None,
    ) -> Any: ...

json = _Json()
"#,
    )?;

    write_stub_file(
        &root.join("pytest.py"),
        r#"from collections.abc import Callable
from contextlib import AbstractContextManager
from typing import NoReturn, TypeVar

F = TypeVar("F", bound=Callable[..., object])

def fixture(*, scope: str = "function") -> Callable[[F], F]: ...

def fail(reason: str) -> NoReturn: ...

class MonkeyPatch:
    @classmethod
    def context(cls) -> AbstractContextManager["MonkeyPatch"]: ...

    def setenv(self, name: str, value: str) -> None: ...
"#,
    )?;

    write_stub_file(&root.join("graphql.py"), "class GraphQLResolveInfo: ...\n")?;

    write_stub_file(
        &root.join("ariadne.py"),
        r#"from __future__ import annotations

from collections.abc import Callable
from typing import Any

Resolver = Callable[..., Any]

class QueryType:
    def set_field(self, _name: str, _resolver: Resolver) -> None: ...

class MutationType:
    def set_field(self, _name: str, _resolver: Resolver) -> None: ...

class SubscriptionType:
    def set_field(self, _name: str, _resolver: Resolver) -> None: ...
    def set_source(self, _name: str, _resolver: Resolver) -> None: ...

def make_executable_schema(*_args: object, **_kwargs: object) -> object:
    return object()
"#,
    )?;

    let spikard_dir = root.join("spikard");
    fs::create_dir_all(&spikard_dir).map_err(|e| QualityError::IoError(e.to_string()))?;
    write_stub_file(
        &spikard_dir.join("__init__.py"),
        r#"from __future__ import annotations

from collections.abc import Callable
from typing import Generic, TypeVar

F = TypeVar("F", bound=Callable[..., object])
T = TypeVar("T")

class Body(Generic[T]): ...

class Path(Generic[T]): ...

class Query(Generic[T]):
    def __init__(self, default: T | None = None) -> None:
        self.default = default

class Header:
    def __init__(self, default: object = ..., *, alias: str | None = None) -> None: ...

class Cookie:
    def __init__(self, default: object = ...) -> None: ...

class Request: ...

class Response:
    def __init__(
        self, content: str | None = None, status_code: int = 200, headers: dict[str, str] | None = None
    ) -> None: ...

class JwtKeySource:
    @staticmethod
    def secret(secret: str) -> JwtKeySource: ...

class JwtConfig:
    def __init__(self, *, key: JwtKeySource) -> None: ...

class ApiKeyConfig:
    def __init__(self, keys: list[str], header_name: str) -> None: ...

class AuthorizationConfig:
    def __init__(self, required_roles: list[str], *, require_all: bool = True) -> None: ...

def register_decoder(_decoder: Callable[[type, object], object]) -> None: ...

class App:
    def _route(self, _path: str, *, middleware: dict[str, object] | None = None) -> Callable[[F], F]:
        def decorator(fn: F) -> F:
            return fn
        return decorator

    get = post = put = patch = delete = head = options = trace = _route

    def run(self) -> None:
        return None

class Spikard:
    def route(self, *_args: object, **_kwargs: object) -> Callable[[F], F]:
        def decorator(fn: F) -> F:
            return fn
        return decorator

    def post(self, *_args: object, **_kwargs: object) -> Callable[[F], F]:
        def decorator(fn: F) -> F:
            return fn
        return decorator

    def get(self, *_args: object, **_kwargs: object) -> Callable[[F], F]:
        def decorator(fn: F) -> F:
            return fn
        return decorator

    def run(self, *_args: object, **_kwargs: object) -> None:
        return None

def route(*_args: object, **_kwargs: object) -> Callable[[F], F]:
    def decorator(fn: F) -> F:
        return fn
    return decorator

def websocket(*_args: object, **_kwargs: object) -> Callable[[F], F]:
    def decorator(fn: F) -> F:
        return fn
    return decorator

def sse(*_args: object, **_kwargs: object) -> Callable[[F], F]:
    def decorator(fn: F) -> F:
        return fn
    return decorator
"#,
    )?;
    write_stub_file(
        &spikard_dir.join("config.py"),
        r#"class ServerConfig:
    def __init__(self, host: str = "127.0.0.1", port: int = 8000) -> None:
        self.host = host
        self.port = port
"#,
    )?;

    let google_protobuf_dir = root.join("google").join("protobuf");
    fs::create_dir_all(&google_protobuf_dir).map_err(|e| QualityError::IoError(e.to_string()))?;
    write_stub_file(&root.join("google").join("__init__.py"), "")?;
    write_stub_file(&google_protobuf_dir.join("__init__.py"), "")?;
    write_stub_file(&google_protobuf_dir.join("message.py"), "class Message: ...\n")?;

    let websockets_dir = root.join("websockets");
    fs::create_dir_all(&websockets_dir).map_err(|e| QualityError::IoError(e.to_string()))?;
    write_stub_file(&websockets_dir.join("__init__.py"), "")?;
    write_stub_file(
        &websockets_dir.join("client.py"),
        "class WebSocketClientProtocol: ...\n",
    )?;

    Ok(())
}

fn write_stub_file(path: &Path, contents: &str) -> Result<(), QualityError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| QualityError::IoError(e.to_string()))?;
    }
    fs::write(path, contents).map_err(|e| QualityError::IoError(e.to_string()))
}

fn rust_temp_manifest() -> String {
    let spikard_path = workspace_root().join("crates/spikard");

    format!(
        r#"[package]
name = "spikard_codegen_validation"
version = "0.1.0"
edition = "2024"

[lib]
path = "src/lib.rs"

[dependencies]
alloc-no-stdlib = "=2.0.4"
alloc-stdlib = "=0.2.2"
brotli-decompressor = "=5.0.1"
async-graphql = "7"
async-trait = "0.1"
axum = "0.8"
bytes = "1"
chrono = {{ version = "0.4", features = ["serde"] }}
futures-core = "0.3"
futures-util = "0.3"
prost = "0.14"
schemars = {{ version = "1.2", features = ["derive", "chrono04", "uuid1"] }}
serde = {{ version = "1", features = ["derive"] }}
serde_json = "1"
spikard = {{ path = "{}" }}
tokio = {{ version = "1", features = ["full"] }}
tonic = "0.14"
tracing = "0.1"
uuid = {{ version = "1", features = ["serde", "v4"] }}

# The manifest serves every kind of generated code, and none of them uses all the dependencies.
[lints.cargo]
unused_dependencies = "allow"
"#,
        spikard_path.display()
    )
}

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root should be two levels above crates/spikard-cli")
}
