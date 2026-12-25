//! Trees of generated files that are committed and compared byte for byte.
//!
//! With `SPIKARD_UPDATE_SNAPSHOTS` set, a test rewrites its tree instead of comparing it.

#![allow(dead_code, reason = "every test that includes this module uses a part of it")]

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

pub const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";

/// The content of files by their path below the directory of the snapshots, with `/` on every platform.
pub type Files = BTreeMap<String, String>;

/// A path of this package.
fn package_file(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(path)
}

/// The text of a file of this package, with the line endings that the repository stores.
pub fn read(path: &str) -> String {
    read_text(&package_file(path))
}

fn read_text(path: &Path) -> String {
    fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
        .replace("\r\n", "\n")
}

/// The last component of the path of a document.
pub fn document_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Compare `actual` with the files in `directory` of this package, which has to hold nothing else.
pub fn assert_tree(directory: &str, actual: &Files) {
    let path = package_file(directory);
    assert!(!actual.is_empty(), "{directory}: no file was generated");
    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        update(&path, actual);
    }
    let differences = differences(&path, actual);
    assert!(
        differences.is_empty(),
        "{directory} differs from the generated files. After an intended change, set {UPDATE_VARIABLE}=1 and run \
         the test again:\n{}",
        differences.join("\n")
    );
}

/// Make `directory` hold `files` and nothing else.
pub fn update(directory: &Path, files: &Files) {
    for name in tree(directory).difference(&files.keys().cloned().collect()) {
        fs::remove_file(directory.join(name)).expect("remove a stale snapshot");
    }
    for (name, content) in files {
        let path = directory.join(name);
        fs::create_dir_all(path.parent().expect("a directory")).expect("create the directory of a snapshot");
        fs::write(path, content).expect("write a snapshot");
    }
}

/// One line for every file that is not the same in `directory` and `actual`.
pub fn differences(directory: &Path, actual: &Files) -> Vec<String> {
    let committed = tree(directory);
    let mut differences: Vec<String> = committed
        .iter()
        .filter(|name| !actual.contains_key(*name))
        .map(|name| format!("{name}: is not generated"))
        .collect();
    for (name, content) in actual {
        if !committed.contains(name) {
            differences.push(format!("{name}: has no snapshot"));
            continue;
        }
        let expected = read_text(&directory.join(name));
        if expected != *content {
            differences.push(format!(
                "{name}: differs from line {}",
                first_difference(&expected, content)
            ));
        }
    }
    differences
}

/// The number of the first line that is not the same.
fn first_difference(expected: &str, actual: &str) -> usize {
    let same = expected
        .split('\n')
        .zip(actual.split('\n'))
        .take_while(|(expected, actual)| expected == actual)
        .count();
    same + 1
}

/// The paths of the files below `directory`. A directory that does not exist has none.
pub fn tree(directory: &Path) -> BTreeSet<String> {
    let mut files = BTreeSet::new();
    let Ok(entries) = fs::read_dir(directory) else {
        return files;
    };
    for entry in entries {
        let entry = entry.expect("an entry");
        let name = entry.file_name().into_string().expect("a name in UTF-8");
        if entry.file_type().expect("a file type").is_dir() {
            files.extend(tree(&entry.path()).into_iter().map(|file| format!("{name}/{file}")));
        } else {
            files.insert(name);
        }
    }
    files
}
