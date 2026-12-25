//! Java output that alef does not configure.
//!
//! `App.java` and the classes behind it are hand-written, because alef renders its own service class in
//! a stage that calls no extension hook. A test here compares them with the service in `alef.toml`.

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

const SERVER_CONFIG: &str = "packages/java/src/main/java/dev/spikard/ServerConfig.java";

const SHORT_PORT_SETTER: &str = "        public Builder withPort(final @Nullable Short value) {
            this.port = value;
            return this;
        }

";

const INT_PORT_SETTER: &str = "        /**
         * Sets the port field.
         *
         * @param value the port, from 0 to 65535
         */
        @com.fasterxml.jackson.annotation.JsonIgnore
        public Builder withPort(final int value) {
            if (value < 0 || value > 65535) {
                throw new IllegalArgumentException(\"port must be between 0 and 65535, but is \" + value);
            }
            return withPort(Short.valueOf((short) value));
        }

";

/// Let the builder of `ServerConfig` take the port as an `int`.
///
/// alef maps the unsigned port to a `Short`, for which a caller has to write `(short) 8000` and which
/// cannot express a port above 32767 as itself.
///
/// # Errors
///
/// Returns an error if alef did not generate the setter in the known form.
pub fn accept_int_port(files: &mut [GeneratedFile]) -> Result<()> {
    replace_exactly(
        files,
        Path::new(SERVER_CONFIG),
        SHORT_PORT_SETTER,
        &format!("{SHORT_PORT_SETTER}{INT_PORT_SETTER}"),
        1,
    )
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
    use super::{
        INT_PORT_SETTER, JDK_BASELINE, SERVER_CONFIG, SHORT_PORT_SETTER, accept_int_port, drop_preview_features,
    };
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

    #[test]
    fn the_builder_takes_an_int_port() {
        let mut files = [GeneratedFile {
            path: PathBuf::from(SERVER_CONFIG),
            content: format!("class A {{\n{SHORT_PORT_SETTER}}}\n"),
            generated_header: true,
        }];
        accept_int_port(&mut files).unwrap();
        assert!(
            files[0]
                .content
                .contains("\n        public Builder withPort(final int value) {\n")
        );
        assert_eq!(
            files[0].content,
            format!("class A {{\n{SHORT_PORT_SETTER}{INT_PORT_SETTER}}}\n")
        );
        files[0].content = "class A {}\n".to_owned();
        assert!(accept_int_port(&mut files).is_err());
    }

    #[test]
    fn the_committed_builder_has_the_setter_this_rewrite_extends() {
        const COMMITTED: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/ServerConfig.java");
        assert_eq!(COMMITTED.matches(SHORT_PORT_SETTER).count(), 1);
    }

    const APP: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/App.java");
    const APP_LIB: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/AppLib.java");
    const SERVER: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/Server.java");
    const SERVER_LIB: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/ServerLib.java");
    const HANDLERS: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/Handlers.java");

    fn names<'a>(items: &'a toml::Value, key: &str) -> Vec<&'a str> {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|item| item[key].as_str().unwrap())
            .collect()
    }

    #[test]
    fn the_hand_written_app_covers_the_configured_service() {
        let config: toml::Value = toml::from_str(include_str!("../../../../alef.toml")).unwrap();
        assert!(
            config["workspace"]["ownership"]["user_owned"]
                .as_array()
                .unwrap()
                .iter()
                .any(|path| path.as_str() == Some("packages/java/src/main/java/dev/spikard/App.java"))
        );

        let services = config["crates"][0]["services"].as_array().unwrap();
        assert_eq!(services.len(), 1);
        let service = &services[0];
        assert_eq!(service["owner_type"].as_str(), Some("App"));
        assert_eq!(service["configurators"].as_array().unwrap().len(), 1);
        assert_eq!(service["configurators"][0].as_str(), Some("config"));
        assert!(APP.contains("public synchronized App config(final ServerConfig config)"));
        assert_eq!(names(&service["registrations"], "method"), ["route"]);
        assert!(APP.contains("public synchronized int registerAppRoute("));

        let variants = names(&service["registrations"][0]["variants"], "name");
        assert!(!variants.is_empty());
        for name in variants {
            assert!(
                APP.contains(&format!("public int {name}(final String path, final Callable handler)")),
                "App.java has no method {name}"
            );
            assert!(
                APP_LIB.contains(&format!("link(\"spikard_app_{name}\", REGISTRATION)")),
                "AppLib.java does not link spikard_app_{name}"
            );
        }
    }

    /// The JVM cannot check a signature, and a call with a missing argument is undefined behaviour. ~keep
    #[test]
    fn the_c_library_takes_the_parameters_the_app_passes() {
        const SERVICE: &str = include_str!("../../../spikard-ffi/src/service.rs");
        for (function, layouts) in [
            ("register_route", "ADDRESS, ADDRESS, ADDRESS, ADDRESS, JAVA_LONG)"),
            ("get", "ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS)"),
        ] {
            let (_, declaration) = SERVICE.split_once(&format!("fn spikard_app_{function}(")).unwrap();
            let (parameters, _) = declaration.split_once(") -> i32 {").unwrap();
            let names: Vec<&str> = parameters
                .lines()
                .filter_map(|line| line.strip_prefix("    ")?.split_once(':'))
                .map(|(name, _)| name)
                .collect();
            let last = if function == "get" { "path" } else { "builder" };
            assert_eq!(
                names,
                ["owner", "callback", "response_free", "context", "context_free", last],
                "spikard_app_{function}"
            );
            assert!(APP_LIB.contains(&format!("FunctionDescriptor.of(JAVA_INT, JAVA_LONG, {layouts}")));
        }
    }

    #[test]
    fn native_functions_are_linked_only_into_static_fields() {
        for (name, source) in [
            ("App", APP),
            ("AppLib", APP_LIB),
            ("Server", SERVER),
            ("ServerLib", SERVER_LIB),
            ("Handlers", HANDLERS),
        ] {
            assert!(!source.contains("\"malloc\""), "{name}");
            assert!(!source.contains("\"free\""), "{name}");
            let linker_calls = source.matches("downcallHandle(").count();
            // `AppLib.link`, and the field that also needs the address of the function. ~keep
            assert_eq!(linker_calls, if name == "AppLib" { 2 } else { 0 }, "{name}");
        }
        for source in [APP_LIB, SERVER_LIB] {
            let links = source.matches(" link(\"").count()
                + source.matches(" link(\n").count()
                + source.matches("AppLib.link(\"").count();
            let fields = source.matches("static final MethodHandle ").count();
            assert_eq!(
                links + source.matches("            LINKER.downcallHandle(").count(),
                fields
            );
        }
    }
}
