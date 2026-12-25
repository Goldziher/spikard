//! Java build settings that alef does not configure.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::{Context as _, Result, ensure};
use std::path::Path;

/// The JDK release the JVM artifacts are compiled for.
///
/// The foreign function and memory API the package calls the C library through is final since JDK
/// 22, and 25 is the first long-term support release after it. The package uses no preview API.
pub const JDK_BASELINE: &str = "25";

/// The property of the Maven project that holds the baseline. The Kotlin build reads it too.
const RELEASE_PROPERTY: &str = "maven.compiler.release";

/// Compile, test and document the Java package without preview features.
///
/// alef passes `--enable-preview` everywhere. A class file compiled with it has a preview minor
/// version, so it loads only on the exact JDK release it was compiled with, and only if that JVM
/// also starts with the flag. Does nothing if alef scaffolded no Maven project.
///
/// # Errors
///
/// Returns an error if the Maven project does not state [`JDK_BASELINE`] as its release, or has a
/// form this rewrite does not recognize.
pub fn drop_preview_features(files: &mut [GeneratedFile]) -> Result<()> {
    let Some(pom) = files
        .iter()
        .find(|file| file.path.ends_with("packages/java/pom.xml"))
        .map(|file| file.path.clone())
    else {
        return Ok(());
    };

    let release = format!("<{RELEASE_PROPERTY}>{JDK_BASELINE}</{RELEASE_PROPERTY}>");
    replace_exactly(files, &pom, &release, &release, 1)
        .with_context(|| format!("the Java package must target JDK {JDK_BASELINE}"))?;
    replace_exactly(
        files,
        &pom,
        &format!("<release>{JDK_BASELINE}</release>"),
        &format!("<release>${{{RELEASE_PROPERTY}}}</release>"),
        1,
    )?;

    for (old, new) in [
        (
            "          <compilerArgs>\n            <arg>--enable-preview</arg>\n          </compilerArgs>\n",
            "",
        ),
        (
            "          <additionalOptions>--enable-preview</additionalOptions>\n",
            "",
        ),
        (
            "--enable-native-access=ALL-UNNAMED --enable-preview ",
            "--enable-native-access=ALL-UNNAMED ",
        ),
    ] {
        replace_exactly(files, &pom, old, new, 1)?;
    }
    ensure_no_preview(files, &pom)
}

fn ensure_no_preview(files: &[GeneratedFile], pom: &Path) -> Result<()> {
    ensure!(
        files
            .iter()
            .filter(|file| file.path == pom)
            .all(|file| !file.content.contains("--enable-preview")),
        "{}: alef passes --enable-preview in a place this rewrite does not know",
        pom.display()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{JDK_BASELINE, drop_preview_features};
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    const POM: &str = "\
    <maven.compiler.release>25</maven.compiler.release>
        <configuration>
          <release>25</release>
          <compilerArgs>
            <arg>--enable-preview</arg>
          </compilerArgs>
          <excludes/>
          <argLine>@{argLine} --enable-native-access=ALL-UNNAMED --enable-preview -Djava.library.path=x</argLine>
          <show>protected</show>
          <additionalOptions>--enable-preview</additionalOptions>
          <sourcepath/>
";

    fn pom(content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from("packages/java/pom.xml"),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn the_maven_project_builds_without_preview_features() {
        let mut files = [pom(POM)];
        drop_preview_features(&mut files).unwrap();
        assert_eq!(
            files[0].content,
            "\
    <maven.compiler.release>25</maven.compiler.release>
        <configuration>
          <release>${maven.compiler.release}</release>
          <excludes/>
          <argLine>@{argLine} --enable-native-access=ALL-UNNAMED -Djava.library.path=x</argLine>
          <show>protected</show>
          <sourcepath/>
"
        );
    }

    #[test]
    fn another_release_is_an_error() {
        let mut files = [pom(&POM.replace("25", "26"))];
        let error = drop_preview_features(&mut files).unwrap_err();
        assert_eq!(error.to_string(), "the Java package must target JDK 25");
    }

    #[test]
    fn an_unknown_use_of_preview_features_is_an_error() {
        let mut files = [pom(&format!("{POM}<jvmArg>--enable-preview</jvmArg>\n"))];
        let error = drop_preview_features(&mut files).unwrap_err();
        assert!(error.to_string().contains("in a place this rewrite does not know"));
    }

    #[test]
    fn a_scaffold_without_a_maven_project_is_left_alone() {
        let mut files = [GeneratedFile {
            path: PathBuf::from("packages/go/go.mod"),
            content: "module x\n".to_owned(),
            generated_header: true,
        }];
        drop_preview_features(&mut files).unwrap();
        assert_eq!(files[0].content, "module x\n");
    }

    #[test]
    fn every_document_states_the_same_baseline() {
        let java = format!("Java {JDK_BASELINE}");
        let jvm = format!("JVM {JDK_BASELINE}");
        for (name, text, statements) in [
            (
                "templates/readme/partials/installation.md.jinja",
                include_str!("../../../../templates/readme/partials/installation.md.jinja"),
                vec![format!("**{java}+** required"), format!("{jvm}+** required")],
            ),
            (
                "templates/readme/language_package.md",
                include_str!("../../../../templates/readme/language_package.md"),
                vec![format!("{java}+ applications")],
            ),
            (
                "alef.toml",
                include_str!("../../../../alef.toml"),
                vec![format!("Java bindings for {java} and later")],
            ),
            (
                "docs/getting-started/installation.md",
                include_str!("../../../../docs/getting-started/installation.md"),
                vec![
                    format!("Requires Java ≥ {JDK_BASELINE}"),
                    format!("Java ≥ {JDK_BASELINE} and Kotlin"),
                ],
            ),
        ] {
            for statement in statements {
                assert!(text.contains(&statement), "{name} must say {statement:?}");
            }
        }
    }
}
