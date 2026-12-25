//! Writes a set of files so that a failure leaves the disk as it was.
//!
//! Every file is written to a staging directory first and moved to its place second. The staging
//! directory is on the same file system, so a move does not copy. A move that fails undoes the earlier ones.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use tempfile::TempDir;
use thiserror::Error;

/// A file to write.
#[derive(Debug, Clone)]
pub struct NewFile {
    /// Where the file belongs
    pub path: PathBuf,
    /// Complete content
    pub content: String,
    /// Whether the file may replace one that is there
    pub replace: bool,
}

/// Why no file was written.
#[derive(Debug, Error)]
pub enum TransactionError {
    /// A file is there that must not be replaced
    #[error("'{path}' exists")]
    Exists {
        /// Path of the file
        path: PathBuf,
    },

    /// The operating system refused a step. The earlier steps are undone.
    #[error("cannot write '{path}'; nothing was changed")]
    Io {
        /// Path of the step
        path: PathBuf,
        /// Reason given by the operating system
        source: io::Error,
    },

    /// A step failed, and so did undoing the earlier ones
    #[error("{cause}, and '{path}' could not be put back; replaced files are kept in '{backup}'")]
    NotUndone {
        /// Why the files were not written
        cause: Box<Self>,
        /// Path that differs from what it was
        path: PathBuf,
        /// Directory with the original files
        backup: PathBuf,
        /// Why undoing failed
        source: io::Error,
    },
}

impl TransactionError {
    fn at(path: &Path) -> impl FnOnce(io::Error) -> Self {
        let path = path.to_path_buf();
        move |source| Self::Io { path, source }
    }
}

/// Write `files`, which all belong to the directory `target`, or none of them.
///
/// The directory is created if it is missing.
///
/// # Errors
///
/// Returns an error if a file exists that must not be replaced, or if a file cannot be written.
pub fn write_all(target: &Path, files: &[NewFile]) -> Result<(), TransactionError> {
    let existing = target
        .ancestors()
        .find(|directory| directory.is_dir())
        .unwrap_or(target);
    // Inside the existing directory, not beside it: a mount point is on another file system than its parent.
    let staging = tempfile::Builder::new()
        .prefix(".spikard-staging-")
        .tempdir_in(existing)
        .map_err(TransactionError::at(existing))?;
    let mut changes = Changes::default();
    let result = if existing == target {
        changes.write_into_existing(staging.path(), files)
    } else {
        changes.create_directory(staging.path(), target, files)
    };
    match result {
        Ok(()) => {
            close(staging);
            Ok(())
        }
        Err(cause) => changes.undo(staging, cause),
    }
}

/// What a transaction changed outside its staging directory so far.
#[derive(Debug, Default)]
struct Changes {
    directories: Vec<PathBuf>,
    files: Vec<PathBuf>,
    /// Where an original is kept, and where it belongs
    replaced: Vec<(PathBuf, PathBuf)>,
}

impl Changes {
    /// Build the whole directory in `staging` and move it to its place in one step.
    fn create_directory(&mut self, staging: &Path, target: &Path, files: &[NewFile]) -> Result<(), TransactionError> {
        let tree = staging.join("tree");
        fs::create_dir(&tree).map_err(TransactionError::at(&tree))?;
        for file in files {
            let relative = file
                .path
                .strip_prefix(target)
                .map_err(|_| TransactionError::at(&file.path)(io::ErrorKind::InvalidInput.into()))?;
            let staged = tree.join(relative);
            if let Some(parent) = staged.parent() {
                fs::create_dir_all(parent).map_err(TransactionError::at(&file.path))?;
            }
            stage(&staged, file)?;
        }
        if let Some(parent) = target.parent() {
            self.ensure_directory(parent)?;
        }
        fs::rename(&tree, target).map_err(TransactionError::at(target))
    }

    /// Write every file to `staging`, then move one after the other to its place.
    fn write_into_existing(&mut self, staging: &Path, files: &[NewFile]) -> Result<(), TransactionError> {
        let staged = |index: usize| staging.join(format!("new-{index}"));
        for (index, file) in files.iter().enumerate() {
            stage(&staged(index), file)?;
        }
        for (index, file) in files.iter().enumerate() {
            let failure = || TransactionError::at(&file.path);
            if let Some(parent) = file.path.parent() {
                self.ensure_directory(parent)?;
            }
            // Creating the file reserves the path: a file that appeared after the planning is never lost.
            match File::create_new(&file.path) {
                Ok(_) => self.files.push(file.path.clone()),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists && file.replace => {
                    let permissions = fs::metadata(&file.path).map_err(failure())?.permissions();
                    fs::set_permissions(staged(index), permissions).map_err(failure())?;
                    let original = staging.join(format!("old-{index}"));
                    fs::rename(&file.path, &original).map_err(failure())?;
                    self.replaced.push((original, file.path.clone()));
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(TransactionError::Exists {
                        path: file.path.clone(),
                    });
                }
                Err(error) => return Err(failure()(error)),
            }
            fs::rename(staged(index), &file.path).map_err(failure())?;
        }
        Ok(())
    }

    fn ensure_directory(&mut self, directory: &Path) -> Result<(), TransactionError> {
        let missing: Vec<&Path> = directory.ancestors().take_while(|path| !path.exists()).collect();
        for path in missing.into_iter().rev() {
            fs::create_dir(path).map_err(TransactionError::at(path))?;
            self.directories.push(path.to_path_buf());
        }
        Ok(())
    }

    /// Undo every change and return `cause`. If that fails, the originals stay in the staging directory.
    fn undo(self, staging: TempDir, cause: TransactionError) -> Result<(), TransactionError> {
        let mut failed = None;
        let mut check = |path: PathBuf, result: io::Result<()>| {
            if let Err(error) = result {
                failed.get_or_insert((path, error));
            }
        };
        for path in self.files {
            let result = fs::remove_file(&path);
            check(path, result);
        }
        for (original, path) in self.replaced {
            let result = fs::rename(original, &path);
            check(path, result);
        }
        for path in self.directories.into_iter().rev() {
            let result = fs::remove_dir(&path);
            check(path, result);
        }
        if let Some((path, source)) = failed {
            return Err(TransactionError::NotUndone {
                cause: Box::new(cause),
                path,
                backup: staging.keep(),
                source,
            });
        }
        close(staging);
        Err(cause)
    }
}

/// Write the content of `file` to `staged`.
fn stage(staged: &Path, file: &NewFile) -> Result<(), TransactionError> {
    File::create_new(staged)
        .and_then(|mut target| target.write_all(file.content.as_bytes()))
        .map_err(TransactionError::at(&file.path))
}

fn close(staging: TempDir) {
    let path = staging.path().to_path_buf();
    if let Err(error) = staging.close() {
        tracing::warn!(path = %path.display(), %error, "cannot remove the staging directory");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use tempfile::tempdir;

    fn file(root: &Path, path: &str, replace: bool) -> NewFile {
        NewFile {
            path: root.join(path),
            content: format!("new {path}"),
            replace,
        }
    }

    /// Every file and directory below `root`, with the content of the files.
    fn tree(root: &Path) -> BTreeMap<PathBuf, Option<String>> {
        let mut entries = BTreeMap::new();
        let mut pending = vec![root.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(directory).expect("read directory") {
                let path = entry.expect("directory entry").path();
                if path.is_dir() {
                    pending.push(path.clone());
                    entries.insert(path, None);
                } else {
                    let content = fs::read_to_string(&path).expect("read file");
                    entries.insert(path, Some(content));
                }
            }
        }
        entries
    }

    #[test]
    fn a_failure_in_the_middle_leaves_an_existing_directory_unchanged() {
        let directory = tempdir().expect("temp dir");
        let root = directory.path();
        fs::write(root.join("mine.txt"), "mine").expect("write user file");
        fs::write(root.join("blocker"), "a file, not a directory").expect("write user file");
        let before = tree(root);

        let files = [
            file(root, "a.txt", false),
            file(root, "src/deep/b.txt", false),
            file(root, "mine.txt", true),
            // The three files above are in place when this one cannot be written.
            file(root, "blocker/c.txt", false),
        ];
        let error = write_all(root, &files).expect_err("a file is where a directory is needed");

        assert!(
            matches!(error, TransactionError::Io { ref path, .. } if *path == root.join("blocker/c.txt")),
            "{error}"
        );
        assert_eq!(tree(root), before);

        write_all(root, &files[..3]).expect("the first three files can be written");
        let after = tree(root);
        assert_eq!(after[&root.join("mine.txt")].as_deref(), Some("new mine.txt"));
        assert_eq!(
            after[&root.join("src/deep/b.txt")].as_deref(),
            Some("new src/deep/b.txt")
        );
        assert_eq!(after.len(), 6, "{after:?}");
    }

    #[test]
    fn a_failure_in_the_middle_leaves_no_new_directory() {
        let directory = tempdir().expect("temp dir");
        let target = directory.path().join("deep/project");
        let files = [file(&target, "a", false), file(&target, "a/b.txt", false)];
        write_all(&target, &files).expect_err("`a` is a file and a directory");
        assert!(tree(directory.path()).is_empty());

        write_all(&target, &files[..1]).expect("one file");
        assert_eq!(tree(&target).len(), 1);
        assert_eq!(tree(directory.path()).len(), 3);
    }

    #[test]
    fn a_file_that_must_stay_stops_the_transaction() {
        let directory = tempdir().expect("temp dir");
        let root = directory.path();
        fs::write(root.join("b.txt"), "mine").expect("write user file");
        let before = tree(root);

        let error = write_all(root, &[file(root, "a.txt", false), file(root, "b.txt", false)])
            .expect_err("the second file exists");

        assert!(
            matches!(error, TransactionError::Exists { ref path } if *path == root.join("b.txt")),
            "{error}"
        );
        assert_eq!(tree(root), before);
    }

    #[cfg(unix)]
    #[test]
    fn a_replaced_file_keeps_its_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let directory = tempdir().expect("temp dir");
        let script = directory.path().join("run.sh");
        fs::write(&script, "mine").expect("write user file");
        fs::set_permissions(&script, fs::Permissions::from_mode(0o750)).expect("set mode");
        write_all(directory.path(), &[file(directory.path(), "run.sh", true)]).expect("replace the file");
        let mode = fs::metadata(&script).expect("metadata").permissions().mode();
        assert_eq!(mode & 0o777, 0o750);
    }
}
