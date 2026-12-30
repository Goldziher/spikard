//! The plan of a write: what happens to each file, decided before any file is touched.

use super::diff;
use super::error::OperationError;
use crate::codegen::{FileOwner, RenderedFile};
use crate::transaction::{self, NewFile, TransactionError};
use crate::workspace::{ProjectPath, Workspace};
use anyhow::anyhow;
use serde::Serialize;
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::{Component, Path, PathBuf};

/// Options of every operation that writes files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WriteOptions {
    mode: Mode,
    force: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Write,
    /// Report the plan
    DryRun,
    /// Fail if the run would change a file
    Check,
    /// Report what the run would change
    Diff,
}

impl WriteOptions {
    pub(super) const fn new(dry_run: bool, force: bool) -> Self {
        let mode = if dry_run { Mode::DryRun } else { Mode::Write };
        Self { mode, force }
    }

    /// Compare the files with those on disk instead of writing them.
    ///
    /// Both options write nothing, so a dry run is included.
    pub(super) const fn comparing(self, check: bool, diff: bool) -> Result<Self, OperationError> {
        let mode = match (check, diff) {
            (true, true) => {
                return Err(OperationError::ExclusiveOptions {
                    first: "check",
                    second: "diff",
                });
            }
            (true, false) => Mode::Check,
            (false, true) => Mode::Diff,
            (false, false) => self.mode,
        };
        Ok(Self { mode, ..self })
    }

    /// Whether the run needs files to compare with.
    pub(super) const fn compares(self) -> bool {
        matches!(self.mode, Mode::Check | Mode::Diff)
    }

    pub(super) const fn writes(self) -> bool {
        matches!(self.mode, Mode::Write)
    }
}

/// What a run does to one file.
///
/// `create`: nothing is there. `overwrite-generated`: Spikard generated the file and replaces it.
/// `skip-user-owned`: Spikard created the file for the user to edit, so it stays as it is. `conflict`:
/// Spikard did not generate the file, so nothing is written at all. `overwrite-forced`: the file would be
/// skipped or conflict, and `force` replaces it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub enum FileAction {
    Create,
    OverwriteGenerated,
    SkipUserOwned,
    Conflict,
    OverwriteForced,
}

impl FileAction {
    /// Spelling of the action in results.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Create => "create",
            Self::OverwriteGenerated => "overwrite-generated",
            Self::SkipUserOwned => "skip-user-owned",
            Self::Conflict => "conflict",
            Self::OverwriteForced => "overwrite-forced",
        }
    }
}

/// One file of a run or of its plan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct FileReport {
    /// Absolute path of the file
    pub path: PathBuf,
    /// What happened to the file or, in a dry run, what would happen
    pub action: FileAction,
    /// What the file is
    pub description: String,
}

/// Result of a generation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct GenerationResult {
    /// Whether this is only the plan and nothing was written
    pub dry_run: bool,
    /// Every file of the run, sorted by path
    pub files: Vec<FileReport>,
    /// Generated code, if it was requested instead of a file
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inline_code: Option<String>,
    /// `true` after a successful `check`: a run would change no file
    #[serde(skip_serializing_if = "Option::is_none")]
    pub up_to_date: Option<bool>,
    /// The answer to `diff`: what a run would change, for `patch -p1` in the project root. Empty if a run
    /// would change nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<String>,
    /// What to check although the run succeeded, such as files that were left as they are
    pub warnings: Vec<String>,
}

/// Write the files of a generation, or compare them with those on disk.
pub(super) fn generate(
    workspace: &Workspace,
    files: Vec<RenderedFile>,
    options: WriteOptions,
) -> Result<GenerationResult, OperationError> {
    let mut diff = None;
    let files = match options.mode {
        Mode::Write | Mode::DryRun => run(workspace, files, options)?,
        Mode::Check => {
            let steps = without_conflicts(decide(workspace, files, options.force)?)?;
            check(&steps)?;
            reports(&steps)
        }
        Mode::Diff => {
            let steps = without_conflicts(decide(workspace, files, options.force)?)?;
            diff = Some(unified_diff(workspace, &steps)?);
            reports(&steps)
        }
    };
    // A comparison is about generated files, so the ones of the user need no mention.
    let warnings = if options.compares() && !files.is_empty() {
        Vec::new()
    } else {
        warnings(&files)
    };
    Ok(GenerationResult {
        dry_run: !options.writes(),
        files,
        inline_code: None,
        up_to_date: (options.mode == Mode::Check).then_some(true),
        diff,
        warnings,
    })
}

/// Warnings about the files of a run.
pub(super) fn warnings(files: &[FileReport]) -> Vec<String> {
    if files.is_empty() {
        return vec!["The schema has nothing to generate a file from.".to_string()];
    }
    files
        .iter()
        .filter(|file| file.action == FileAction::SkipUserOwned)
        .map(|file| {
            format!(
                "'{}' is yours to edit and stays as it is. Pass --force (`force` in MCP) to replace it.",
                file.path.display()
            )
        })
        .collect()
}

/// Resolve a file or directory that the operation reads.
pub(super) fn input(workspace: &Workspace, path: &ProjectPath) -> Result<PathBuf, OperationError> {
    let resolved = workspace.resolve(path)?;
    if resolved.exists() {
        Ok(resolved)
    } else {
        Err(OperationError::InputNotFound {
            path: resolved,
            root: workspace.root().to_path_buf(),
        })
    }
}

/// A rendered file, where it goes and what happens there.
struct Step {
    file: RenderedFile,
    action: FileAction,
}

impl Step {
    /// Whether the file is missing or has another content. Line endings do not count, because Git can
    /// convert them in a checkout.
    fn changes_the_disk(&self) -> bool {
        self.action != FileAction::SkipUserOwned
            && std::fs::read_to_string(&self.file.path)
                .map_or(true, |content| content.replace("\r\n", "\n") != self.file.content)
    }
}

/// Decide what happens to every file and, if `options` say so, do it.
///
/// A conflict stops the run before the first write. A dry run reports the conflict as an action.
pub(super) fn run(
    workspace: &Workspace,
    files: Vec<RenderedFile>,
    options: WriteOptions,
) -> Result<Vec<FileReport>, OperationError> {
    let steps = decide(workspace, files, options.force)?;
    let reports = reports(&steps);
    if options.writes() {
        apply(without_conflicts(steps)?, options.force)?;
    }
    Ok(reports)
}

/// Like [`run`], for files that make up the directory `target`: either all of them are written or none.
///
/// A file at one of the paths `kept` stays as it is instead of being a conflict.
pub(super) fn run_in_directory(
    workspace: &Workspace,
    files: Vec<RenderedFile>,
    options: WriteOptions,
    target: &Path,
    kept: &[PathBuf],
) -> Result<Vec<FileReport>, OperationError> {
    let mut steps = decide(workspace, files, options.force)?;
    for step in &mut steps {
        if step.action == FileAction::Conflict && kept.contains(&step.file.path) {
            step.action = FileAction::SkipUserOwned;
        }
    }
    let reports = reports(&steps);
    if !options.writes() {
        return Ok(reports);
    }
    let files: Vec<NewFile> = without_conflicts(steps)?
        .into_iter()
        .filter(|step| step.action != FileAction::SkipUserOwned)
        .map(|step| NewFile {
            path: step.file.path,
            content: step.file.content,
            replace: options.force || step.action != FileAction::Create,
        })
        .collect();
    transaction::write_all(target, &files).map_err(|error| match error {
        TransactionError::Exists { path } => OperationError::WriteConflict { paths: vec![path] },
        error => OperationError::Failed(error.into()),
    })?;
    Ok(reports)
}

/// Decide what happens to every file, sorted by path. Two files with one path are refused.
fn decide(workspace: &Workspace, files: Vec<RenderedFile>, force: bool) -> Result<Vec<Step>, OperationError> {
    let mut steps = files
        .into_iter()
        .map(|file| plan(workspace, file, force))
        .collect::<Result<Vec<_>, _>>()?;
    steps.sort_by(|left, right| left.file.path.cmp(&right.file.path));
    refuse_duplicates(&steps)?;
    Ok(steps)
}

/// Windows and macOS ignore the case of a path, so it does not count on any platform.
fn refuse_duplicates(steps: &[Step]) -> Result<(), OperationError> {
    let mut taken = BTreeSet::new();
    for step in steps {
        let path = &step.file.path;
        if !taken.insert(path.to_string_lossy().to_lowercase()) {
            return Err(OperationError::DuplicateOutput { path: path.clone() });
        }
        tracing::debug!(path = %path.display(), action = step.action.as_str(), "planned file");
    }
    Ok(())
}

fn reports(steps: &[Step]) -> Vec<FileReport> {
    steps
        .iter()
        .map(|step| FileReport {
            path: step.file.path.clone(),
            action: step.action,
            description: step.file.description.clone(),
        })
        .collect()
}

fn without_conflicts(steps: Vec<Step>) -> Result<Vec<Step>, OperationError> {
    let paths: Vec<PathBuf> = steps
        .iter()
        .filter(|step| step.action == FileAction::Conflict)
        .map(|step| step.file.path.clone())
        .collect();
    if paths.is_empty() {
        Ok(steps)
    } else {
        Err(OperationError::WriteConflict { paths })
    }
}

/// Fail if a run would change a file.
fn check(steps: &[Step]) -> Result<(), OperationError> {
    let paths: Vec<PathBuf> = steps
        .iter()
        .filter(|step| step.changes_the_disk())
        .map(|step| step.file.path.clone())
        .collect();
    if paths.is_empty() {
        Ok(())
    } else {
        Err(OperationError::StaleOutput { paths })
    }
}

/// What a run would change, in one patch.
fn unified_diff(workspace: &Workspace, steps: &[Step]) -> Result<String, OperationError> {
    let mut diffs = String::new();
    for step in steps.iter().filter(|step| step.changes_the_disk()) {
        let path = &step.file.path;
        let old = match step.action {
            FileAction::Create => None,
            _ => Some(
                std::fs::read_to_string(path)
                    .map_err(|error| anyhow!(error).context(format!("cannot compare with '{}'", path.display())))?,
            ),
        };
        let name = portable(path.strip_prefix(workspace.root()).unwrap_or(path));
        diffs.push_str(&diff::unified(&name, old.as_deref(), &step.file.content));
    }
    Ok(diffs)
}

/// `path` with the separators of a patch.
fn portable(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(name) => Some(name.to_string_lossy()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Write the files of a plan without conflicts.
fn apply(steps: Vec<Step>, force: bool) -> Result<(), OperationError> {
    for Step { file, action } in steps {
        match action {
            FileAction::SkipUserOwned => {}
            // A file that appeared after the planning is not known to be replaceable.
            FileAction::Create if !force => {
                if !file.create()? {
                    return Err(OperationError::WriteConflict { paths: vec![file.path] });
                }
            }
            _ => {
                file.write()?;
            }
        }
    }
    Ok(())
}

fn plan(workspace: &Workspace, mut file: RenderedFile, force: bool) -> Result<Step, OperationError> {
    if let Some(path) = file_above(workspace, &file.path) {
        return Err(OperationError::OutputIsFile { path });
    }
    // The marker names the file as the run does, not as a link at its path does.
    let name = file.path.file_name().unwrap_or_default().to_os_string();
    // File names can come from the schema, so every path is checked, not only the requested output.
    file.path = workspace.confine(&file.path)?;
    if file.path.is_dir() {
        return Err(OperationError::OutputIsDirectory { path: file.path });
    }
    let action = if file.path.exists() {
        match (existing_owner(workspace, &file, &name)?, file.owner) {
            (Some(FileOwner::Generated), Some(FileOwner::Generated)) => FileAction::OverwriteGenerated,
            _ if force => FileAction::OverwriteForced,
            (Some(FileOwner::Skeleton), Some(FileOwner::Skeleton)) => FileAction::SkipUserOwned,
            _ => FileAction::Conflict,
        }
    } else {
        FileAction::Create
    };
    Ok(Step { file, action })
}

/// The file of the project that is where a directory above `path` should be.
fn file_above(workspace: &Workspace, path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .filter_map(|above| workspace.confine(above).ok())
        .find(|above| above.exists())
        .filter(|above| above.is_file())
}

/// Who owns the file that is at the path of `file` now.
///
/// A file that cannot be read or is not text has no header, so it is not replaced.
fn existing_owner(
    workspace: &Workspace,
    file: &RenderedFile,
    name: &OsStr,
) -> Result<Option<FileOwner>, OperationError> {
    let read = |path: &Path| std::fs::read_to_string(path).ok();
    Ok(match &file.marked_by {
        Some(marked_by) => read(&workspace.confine(marked_by)?).and_then(|marker| FileOwner::of_covered(name, &marker)),
        None => read(&file.path).and_then(|content| FileOwner::of(&content)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codegen::TargetLanguage;
    use std::fs;
    use tempfile::{TempDir, tempdir};

    const WRITE: WriteOptions = WriteOptions::new(false, false);
    const FORCE: WriteOptions = WriteOptions::new(false, true);
    const DRY_RUN: WriteOptions = WriteOptions::new(true, false);

    fn project() -> (TempDir, Workspace) {
        let directory = tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");
        (directory, workspace)
    }

    fn generated(name: &str, code: &str) -> RenderedFile {
        RenderedFile::generated(name.into(), String::new(), TargetLanguage::Python, code)
    }

    fn skeleton(name: &str, code: &str) -> RenderedFile {
        RenderedFile::skeleton(name.into(), String::new(), TargetLanguage::Python, code)
    }

    fn actions(reports: &[FileReport]) -> Vec<FileAction> {
        reports.iter().map(|report| report.action).collect()
    }

    #[test]
    fn a_generated_file_is_replaced_and_a_skeleton_is_kept() {
        let (_directory, workspace) = project();
        let files = |version: &str| vec![generated("api.py", version), skeleton("handlers.py", version)];

        let first = run(&workspace, files("first = 1\n"), WRITE).expect("first run");
        assert_eq!(actions(&first), [FileAction::Create, FileAction::Create]);
        let second = run(&workspace, files("second = 2\n"), WRITE).expect("second run");
        assert_eq!(
            actions(&second),
            [FileAction::OverwriteGenerated, FileAction::SkipUserOwned]
        );
        assert!(warnings(&first).is_empty());
        let warnings = warnings(&second);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("handlers.py"), "{warnings:?}");

        let read = |name: &str| fs::read_to_string(workspace.root().join(name)).expect("read file");
        assert!(read("api.py").contains("second"));
        assert!(read("handlers.py").contains("first"));
    }

    #[test]
    fn a_conflict_stops_the_run_before_the_first_write() {
        let (_directory, workspace) = project();
        let mine = workspace.root().join("b.py");
        fs::write(&mine, "mine = True\n").expect("write user file");
        let files = || vec![generated("a.py", "a = 1\n"), generated("b.py", "b = 1\n")];

        let plan = run(&workspace, files(), DRY_RUN).expect("plan");
        assert_eq!(actions(&plan), [FileAction::Create, FileAction::Conflict]);
        let error = run(&workspace, files(), WRITE).expect_err("conflict");
        assert!(matches!(error, OperationError::WriteConflict { ref paths } if *paths == [mine.clone()]));
        assert!(!workspace.root().join("a.py").exists());
        assert_eq!(fs::read_to_string(&mine).expect("read user file"), "mine = True\n");

        let forced = run(&workspace, files(), FORCE).expect("forced run");
        assert_eq!(actions(&forced), [FileAction::Create, FileAction::OverwriteForced]);
        assert!(fs::read_to_string(&mine).expect("read file").contains("b = 1"));
    }

    #[test]
    fn a_file_that_appears_after_the_planning_is_a_conflict() {
        let (_directory, workspace) = project();
        let steps = |force| {
            let step = plan(&workspace, generated("api.py", "a = 1\n"), force).expect("plan");
            assert_eq!(step.action, FileAction::Create);
            vec![step]
        };
        let path = workspace.root().join("api.py");

        let planned = steps(false);
        let planned_by_force = steps(true);
        fs::write(&path, "mine = True\n").expect("write user file");

        let error = apply(planned, false).expect_err("conflict");
        assert!(matches!(error, OperationError::WriteConflict { ref paths } if *paths == [path.clone()]));
        assert_eq!(fs::read_to_string(&path).expect("read user file"), "mine = True\n");

        apply(planned_by_force, true).expect("forced run");
        assert!(fs::read_to_string(&path).expect("read file").contains("a = 1"));
    }

    #[test]
    fn two_files_with_one_path_are_refused_before_the_first_write() {
        let (_directory, workspace) = project();
        for options in [WRITE, FORCE, DRY_RUN] {
            let files = vec![
                generated("b.py", "b = 1\n"),
                generated("a.py", "a = 1\n"),
                generated("./b.py", "b = 2\n"),
            ];
            let error = run(&workspace, files, options).expect_err("one path for two files");
            let expected = workspace.root().join("b.py");
            assert!(
                matches!(error, OperationError::DuplicateOutput { ref path } if *path == expected),
                "{error}"
            );
            assert!(error.to_string().contains("b.py"), "{error}");
        }
        assert!(!workspace.root().join("a.py").exists());
    }

    #[test]
    fn files_that_differ_only_in_case_are_refused() {
        let (_directory, workspace) = project();
        let files = vec![generated("User.py", "a = 1\n"), generated("user.py", "b = 1\n")];
        let error = run(&workspace, files, WRITE).expect_err("one file on Windows and macOS");
        assert!(matches!(error, OperationError::DuplicateOutput { .. }), "{error}");
    }

    fn compare(
        workspace: &Workspace,
        version: &str,
        options: WriteOptions,
    ) -> Result<GenerationResult, OperationError> {
        let files = vec![generated("src/api.py", version), skeleton("src/handlers.py", version)];
        generate(workspace, files, options)
    }

    const CHECK: WriteOptions = WriteOptions {
        mode: Mode::Check,
        force: false,
    };
    const DIFF: WriteOptions = WriteOptions {
        mode: Mode::Diff,
        force: false,
    };

    #[test]
    fn a_check_lists_missing_and_changed_files_and_writes_nothing() {
        let (_directory, workspace) = project();
        let api = workspace.root().join("src/api.py");
        let handlers = workspace.root().join("src/handlers.py");
        let stale = |version: &str| match compare(&workspace, version, CHECK) {
            Err(OperationError::StaleOutput { paths }) => paths,
            other => panic!("expected stale files, got {other:?}"),
        };

        assert_eq!(stale("a = 1\n"), [api.clone(), handlers.clone()]);
        assert!(!workspace.root().join("src").exists());

        compare(&workspace, "a = 1\n", WRITE).expect("write");
        fs::write(
            &handlers,
            fs::read_to_string(&handlers)
                .expect("read")
                .replace("a = 1", "mine = 1"),
        )
        .expect("edit the skeleton");
        let fresh = compare(&workspace, "a = 1\n", CHECK).expect("up to date");
        assert_eq!(fresh.up_to_date, Some(true));
        assert!(fresh.dry_run && fresh.warnings.is_empty(), "{fresh:?}");

        let before = fs::read_to_string(&api).expect("read");
        assert_eq!(stale("a = 2\n"), std::slice::from_ref(&api));
        assert_eq!(fs::read_to_string(&api).expect("read"), before);
    }

    #[test]
    fn a_check_ignores_converted_line_endings() {
        let (_directory, workspace) = project();
        compare(&workspace, "a = 1\n", WRITE).expect("write");
        let api = workspace.root().join("src/api.py");
        let converted = fs::read_to_string(&api).expect("read").replace('\n', "\r\n");
        fs::write(&api, converted).expect("convert");
        compare(&workspace, "a = 1\n", CHECK).expect("up to date");
        assert_eq!(
            compare(&workspace, "a = 1\n", DIFF).expect("diff").diff.as_deref(),
            Some("")
        );
    }

    #[test]
    fn a_comparison_refuses_a_file_of_the_user() {
        let (_directory, workspace) = project();
        fs::create_dir(workspace.root().join("src")).expect("create directory");
        fs::write(workspace.root().join("src/api.py"), "mine = 1\n").expect("write user file");
        for options in [CHECK, DIFF] {
            let error = compare(&workspace, "a = 1\n", options).expect_err("conflict");
            assert!(matches!(error, OperationError::WriteConflict { .. }), "{error}");
        }
    }

    #[test]
    fn a_diff_names_files_relative_to_the_root_and_leaves_skeletons_out() {
        let (_directory, workspace) = project();
        let diff = |version: &str| {
            let result = compare(&workspace, version, DIFF).expect("diff");
            assert!(result.dry_run);
            result.diff.expect("a diff")
        };
        let new = diff("a = 1\n");
        assert!(new.starts_with("--- /dev/null\n+++ b/src/api.py\n@@ -0,0 "), "{new}");
        assert!(new.contains("+++ b/src/handlers.py\n"), "{new}");

        compare(&workspace, "a = 1\n", WRITE).expect("write");
        assert_eq!(diff("a = 1\n"), "");
        let changed = diff("a = 2\n");
        assert!(changed.starts_with("--- a/src/api.py\n+++ b/src/api.py\n"), "{changed}");
        assert!(changed.ends_with("-a = 1\n+a = 2\n"), "{changed}");
        assert!(!changed.contains("handlers.py"), "{changed}");
    }

    #[test]
    fn check_and_diff_exclude_each_other() {
        assert_eq!(WRITE.comparing(true, false).expect("check"), CHECK);
        assert_eq!(DRY_RUN.comparing(false, true).expect("diff"), DIFF);
        assert_eq!(FORCE.comparing(false, false).expect("neither"), FORCE);
        let error = WRITE.comparing(true, true).expect_err("both");
        assert_eq!(error.to_string(), "`check` and `diff` cannot be combined");
    }

    #[test]
    fn a_generated_file_does_not_replace_a_skeleton() {
        let (_directory, workspace) = project();
        run(&workspace, vec![skeleton("handlers.py", "mine = 1\n")], WRITE).expect("skeleton");
        let error = run(&workspace, vec![generated("handlers.py", "other = 1\n")], WRITE).expect_err("conflict");
        assert!(matches!(error, OperationError::WriteConflict { .. }));
    }

    #[test]
    fn a_file_without_a_place_for_a_marker_uses_the_one_next_to_it() {
        let (_directory, workspace) = project();
        let files = || {
            vec![
                RenderedFile::covered_by("routes.json".into(), String::new(), "[]", "sidecar.json".into()),
                RenderedFile::json_object_covering(
                    "sidecar.json".into(),
                    String::new(),
                    "{\n  \"a\": 1\n}",
                    &["routes.json"],
                ),
            ]
        };
        fs::write(workspace.root().join("routes.json"), "[1]").expect("write user file");
        let plan = run(&workspace, files(), DRY_RUN).expect("plan");
        assert_eq!(actions(&plan), [FileAction::Conflict, FileAction::Create]);

        run(&workspace, files(), FORCE).expect("forced run");
        let plan = run(&workspace, files(), DRY_RUN).expect("plan");
        assert_eq!(
            actions(&plan),
            [FileAction::OverwriteGenerated, FileAction::OverwriteGenerated]
        );
    }

    #[test]
    fn a_marker_does_not_cover_a_file_that_its_run_left_out() {
        let (_directory, workspace) = project();
        let marker = |files: &[&str]| {
            RenderedFile::json_object_covering("sidecar.json".into(), String::new(), "{\n  \"a\": 1\n}", files)
        };
        run(&workspace, vec![marker(&[])], WRITE).expect("a run without the routes");
        let mine = workspace.root().join("routes.json");
        fs::write(&mine, "[1]").expect("write user file");

        let routes = RenderedFile::covered_by("routes.json".into(), String::new(), "[]", "sidecar.json".into());
        let error = run(&workspace, vec![routes, marker(&["routes.json"])], WRITE).expect_err("conflict");

        assert!(matches!(error, OperationError::WriteConflict { ref paths } if *paths == [mine.clone()]));
        assert_eq!(fs::read_to_string(&mine).expect("read user file"), "[1]");
    }

    #[test]
    fn a_file_name_that_leaves_the_root_is_refused_before_the_first_write() {
        let (_directory, workspace) = project();
        let error = run(
            &workspace,
            vec![generated("a.py", "a = 1\n"), generated("../b.py", "b = 1\n")],
            FORCE,
        )
        .expect_err("outside the root");
        assert!(matches!(error, OperationError::Workspace(_)), "{error}");
        assert!(!workspace.root().join("a.py").exists());
    }

    #[test]
    fn a_directory_is_never_replaced() {
        let (_directory, workspace) = project();
        fs::create_dir(workspace.root().join("api.py")).expect("create directory");
        let error = run(&workspace, vec![generated("api.py", "a = 1\n")], FORCE).expect_err("a directory is there");
        assert!(matches!(error, OperationError::OutputIsDirectory { .. }));
    }

    #[test]
    fn a_file_is_never_used_as_a_directory() {
        let (_directory, workspace) = project();
        fs::write(workspace.root().join("api.py"), "mine\n").expect("write user file");
        let error =
            run(&workspace, vec![generated("api.py/models.py", "a = 1\n")], FORCE).expect_err("a file is there");
        assert!(
            matches!(&error, OperationError::OutputIsFile { path } if path.ends_with("api.py")),
            "{error}"
        );
    }
}
