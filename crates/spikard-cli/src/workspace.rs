//! The project root that every path of an operation has to stay in.
//!
//! Requests carry [`ProjectPath`] values, which have no accessor for the raw path. The only way to a
//! path that can be opened is [`Workspace::resolve`], so an operation cannot skip the check.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// File that marks the root of a project.
pub const PROJECT_FILE: &str = "spikard.toml";

/// Path of a file or directory in the project. A relative path starts at the project root. A path that
/// leaves the root, also through a symbolic link, is refused.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ProjectPath(PathBuf);

impl From<OsString> for ProjectPath {
    fn from(path: OsString) -> Self {
        Self(path.into())
    }
}

impl From<PathBuf> for ProjectPath {
    fn from(path: PathBuf) -> Self {
        Self(path)
    }
}

impl From<&str> for ProjectPath {
    fn from(path: &str) -> Self {
        Self(path.into())
    }
}

impl From<ProjectPath> for OsString {
    fn from(path: ProjectPath) -> Self {
        path.0.into_os_string()
    }
}

impl fmt::Display for ProjectPath {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.display().fmt(formatter)
    }
}

/// Why a path or a project root was refused.
#[derive(Debug, Error)]
pub enum WorkspaceError {
    /// The project root does not exist or cannot be read
    #[error("the project root '{path}' cannot be used")]
    UnusableRoot {
        /// Requested root
        path: PathBuf,
        /// Reason given by the operating system
        source: io::Error,
    },

    /// Nothing names a project root
    #[error("no project root: neither '{start}' nor a directory above it holds {PROJECT_FILE}")]
    NoProjectRoot {
        /// Directory where the search started
        start: PathBuf,
    },

    /// The path is not below the project root
    #[error("'{path}' is outside the project root '{root}'")]
    OutsideRoot {
        /// Path of the request
        path: PathBuf,
        /// Project root
        root: PathBuf,
    },

    /// The path cannot be followed, so it is unknown whether it stays in the project root
    #[error("'{path}' cannot be resolved below the project root")]
    Unresolvable {
        /// Path of the request
        path: PathBuf,
        /// Reason given by the operating system
        source: io::Error,
    },
}

/// A project root. Paths are resolved against it and refused if they leave it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Workspace {
    root: PathBuf,
}

impl Workspace {
    /// Use `root` as the project root.
    ///
    /// # Errors
    ///
    /// Returns an error if `root` is not a readable directory.
    pub fn at(root: &Path) -> Result<Self, WorkspaceError> {
        let unusable = |source| WorkspaceError::UnusableRoot {
            path: root.to_path_buf(),
            source,
        };
        let canonical = std::fs::canonicalize(root).map_err(unusable)?;
        if !canonical.is_dir() {
            return Err(unusable(io::ErrorKind::NotADirectory.into()));
        }
        Ok(Self { root: canonical })
    }

    /// Use the closest directory that holds `spikard.toml`, from `start` upwards.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no such directory. The caller decides whether anything else may
    /// serve as the root.
    pub fn discover(start: &Path) -> Result<Self, WorkspaceError> {
        start
            .ancestors()
            .find(|directory| directory.join(PROJECT_FILE).is_file())
            .map_or_else(
                || {
                    Err(WorkspaceError::NoProjectRoot {
                        start: start.to_path_buf(),
                    })
                },
                Self::at,
            )
    }

    /// The project root, without symbolic links.
    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Turn a path of a request into a path that can be opened. The path need not exist.
    ///
    /// # Errors
    ///
    /// Returns an error if the path leaves the project root or cannot be followed.
    pub fn resolve(&self, path: &ProjectPath) -> Result<PathBuf, WorkspaceError> {
        self.confine(&path.0)
    }

    /// Turn any path, such as the import of a schema, into a path that can be opened.
    ///
    /// # Errors
    ///
    /// Returns an error if the path leaves the project root or cannot be followed.
    pub fn confine(&self, path: &Path) -> Result<PathBuf, WorkspaceError> {
        let real = canonicalize_existing(&self.root.join(path)).map_err(|source| WorkspaceError::Unresolvable {
            path: path.to_path_buf(),
            source,
        })?;
        if !real.starts_with(&self.root) {
            return Err(WorkspaceError::OutsideRoot {
                path: path.to_path_buf(),
                root: self.root.clone(),
            });
        }
        Ok(real)
    }
}

/// Follow the links of the part of `path` that exists and append the rest.
///
/// The rest must consist of plain names, because `..` after a missing directory has no meaning. A
/// dangling link is an error: its target is not known to be inside or outside.
fn canonicalize_existing(path: &Path) -> io::Result<PathBuf> {
    let mut missing = Vec::new();
    let mut existing = path;
    loop {
        match std::fs::canonicalize(existing) {
            Ok(mut real) => {
                real.extend(missing.iter().rev());
                return Ok(real);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound && existing.symlink_metadata().is_err() => {
                let (Some(Component::Normal(name)), Some(parent)) =
                    (existing.components().next_back(), existing.parent())
                else {
                    return Err(error);
                };
                missing.push(name);
                existing = parent;
            }
            Err(error) => return Err(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn paths_below_the_root_are_resolved_whether_they_exist_or_not() {
        let directory = tempdir().expect("temp dir");
        fs::create_dir(directory.path().join("src")).expect("create directory");
        let workspace = Workspace::at(directory.path()).expect("root");
        let root = workspace.root().to_path_buf();

        for (path, expected) in [
            (".", root.clone()),
            ("src", root.join("src")),
            ("src/../api.py", root.join("api.py")),
            ("new/deep/api.py", root.join("new/deep/api.py")),
        ] {
            assert_eq!(workspace.resolve(&path.into()).expect(path), expected);
        }
        let absolute = root.join("api.py");
        assert_eq!(workspace.confine(&absolute).expect("absolute path"), absolute);
    }

    #[test]
    fn paths_that_leave_the_root_are_refused() {
        let directory = tempdir().expect("temp dir");
        let root = directory.path().join("root");
        fs::create_dir(&root).expect("create root");
        let sibling = directory.path().join("root-sibling");
        fs::create_dir(&sibling).expect("create sibling");
        let workspace = Workspace::at(&root).expect("root");

        for path in [
            PathBuf::from(".."),
            PathBuf::from("../root-sibling/file"),
            sibling.join("file"),
        ] {
            let error = workspace.confine(&path).expect_err("outside the root");
            assert!(matches!(error, WorkspaceError::OutsideRoot { .. }), "{error}");
        }
        let error = workspace
            .confine(Path::new("missing/../../file"))
            .expect_err("a parent of a missing directory");
        assert!(matches!(error, WorkspaceError::Unresolvable { .. }), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn links_are_followed_before_the_check() {
        use std::os::unix::fs::symlink;

        let directory = tempdir().expect("temp dir");
        let root = directory.path().join("root");
        fs::create_dir_all(root.join("src")).expect("create root");
        symlink(directory.path(), root.join("out")).expect("link to the outside");
        symlink(root.join("src"), root.join("in")).expect("link to the inside");
        symlink(directory.path().join("missing"), root.join("dangling")).expect("dangling link");
        let workspace = Workspace::at(&root).expect("root");

        assert_eq!(
            workspace.confine(Path::new("in/api.py")).expect("link inside"),
            workspace.root().join("src/api.py")
        );
        assert!(matches!(
            workspace.confine(Path::new("out/file")),
            Err(WorkspaceError::OutsideRoot { .. })
        ));
        for path in ["dangling", "dangling/file"] {
            assert!(
                matches!(
                    workspace.confine(Path::new(path)),
                    Err(WorkspaceError::Unresolvable { .. })
                ),
                "{path}"
            );
        }
    }

    #[test]
    fn the_root_is_the_closest_directory_with_a_project_file() {
        let directory = tempdir().expect("temp dir");
        let nested = directory.path().join("a/b");
        fs::create_dir_all(&nested).expect("create directories");
        fs::write(directory.path().join("a").join(PROJECT_FILE), "").expect("write project file");

        let workspace = Workspace::discover(&nested).expect("project root");
        assert_eq!(
            workspace,
            Workspace::at(&directory.path().join("a")).expect("same root")
        );
    }

    #[test]
    fn a_file_or_a_missing_directory_is_no_root() {
        let directory = tempdir().expect("temp dir");
        let file = directory.path().join("file");
        fs::write(&file, "").expect("write file");
        for path in [file, directory.path().join("missing")] {
            assert!(matches!(Workspace::at(&path), Err(WorkspaceError::UnusableRoot { .. })));
        }
    }
}
