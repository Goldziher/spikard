//! The C function that copies text into a string of the C library.
//!
//! alef exports `spikard_free_string`, but nothing that creates such a string. A host that has to hand
//! the library a string it owns would otherwise need the C allocator of the platform, which not every
//! host can reach.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::Result;
use std::path::Path;

const LIB: &str = "crates/spikard-ffi/src/lib.rs";
const ALLOC_STRING: &str = include_str!("../templates/ffi/alloc_string.rs.jinja");

/// The first line of the documentation of `spikard_free_string`.
const FREE_STRING_DOC: &str = "/// Free a string previously returned by this library.\n";

/// Export `spikard_alloc_string` beside `spikard_free_string`.
///
/// # Errors
///
/// Returns an error if alef did not generate `spikard_free_string` in the known form.
pub fn export_alloc_string(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(
        files,
        Path::new(LIB),
        FREE_STRING_DOC,
        &format!("{ALLOC_STRING}\n{FREE_STRING_DOC}"),
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::{FREE_STRING_DOC, LIB, export_alloc_string};
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    fn lib(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(LIB),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn the_function_is_added_before_the_one_that_frees_its_result() {
        let mut files = [lib(&format!("mod a;\n{FREE_STRING_DOC}fn free() {{}}\n"))];
        export_alloc_string(&mut files).unwrap();
        let content = &files[0].content;
        let alloc = content
            .find("pub unsafe extern \"C\" fn spikard_alloc_string(")
            .unwrap();
        assert!(content.starts_with("mod a;\n/// Copy "));
        assert!(alloc < content.find(FREE_STRING_DOC).unwrap());
        assert!(content.ends_with(&format!("}}\n\n{FREE_STRING_DOC}fn free() {{}}\n")));
    }

    #[test]
    fn a_library_without_the_free_function_is_an_error() {
        let mut files = [lib("mod a;\n")];
        assert!(export_alloc_string(&mut files).is_err());
        assert_eq!(files[0].content, "mod a;\n");
    }
}
