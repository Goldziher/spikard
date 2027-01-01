//! The C# server API: `App`, `Request` and `SpikardHttpException`.
//!
//! alef writes the C# service wrapper to `App.cs` and `ServiceNativeMethods.cs` in a stage that calls
//! no extension hook, and that wrapper has lower-case methods, status codes instead of exceptions and
//! a handler of any delegate type. This module emits other files instead. Hand-owned files without
//! code take the place of alef's; `[workspace.ownership]` in `alef.toml` lists them, so alef does not
//! write them.
//!
//! The templates rely on this contract of the C ABI:
//!
//! - `spikard_app_register_route(owner, builder, callback, context, context_free)` and
//!   `spikard_app_<verb>(owner, path, callback, context, context_free)` register a route. The library calls
//!   `context_free(context)` once for each of these calls, also for one that fails.
//! - `callback(context, const SPIKARDRequestView *, token)` starts one request and must not block. The view
//!   stays valid until the token is answered, by `spikard_respond` or `spikard_respond_error`, from any
//!   thread. `spikard_request_on_cancel(token, callback, context)` reports a cancelled request.
//! - `spikard_app_start(owner)` binds the address and returns a server handle, or 0 with the last error
//!   set. It uses up `owner`, also when it fails.
//! - `spikard_server_wait(server, timeout_ms)` blocks until the server has ended; `UINT64_MAX` has no
//!   limit. It and `spikard_server_stop(server, timeout_ms)` return 0 for a clean end and 9 for a server
//!   that has stopped but aborted requests at the shutdown timeout, which is an error.
//!   `spikard_server_stop` returns 8 for a server that was stopped before, which is not.

use crate::config::HttpExtensionConfig;
use crate::emit::{app_routes, problem};
use alef::core::backend::GeneratedFile;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use minijinja::{Environment, context, syntax::SyntaxConfig};
use std::path::{Path, PathBuf};

const SOURCE_DIR: &str = "packages/csharp/src/Spikard";
const BUILD_PROPS: &str = "packages/csharp/Directory.Build.props";
const EDITORCONFIG: &str = "packages/csharp/.editorconfig";

const TEMPLATES: [(&str, &str); 5] = [
    (
        "AppNativeMethods.cs",
        include_str!("../templates/csharp/AppNativeMethods.cs.jinja"),
    ),
    ("AppService.cs", include_str!("../templates/csharp/AppService.cs.jinja")),
    (
        "HandlerBridge.cs",
        include_str!("../templates/csharp/HandlerBridge.cs.jinja"),
    ),
    ("Request.cs", include_str!("../templates/csharp/Request.cs.jinja")),
    (
        "SpikardHttpException.cs",
        include_str!("../templates/csharp/SpikardHttpException.cs.jinja"),
    ),
];

/// Makes the Roslyn naming analyzer reject a public name that does not start with a capital letter.
///
/// The compiler ignores the severity of a naming rule, so the severity of IDE1006 is set too.
const NAMING_RULE: &str = "
dotnet_diagnostic.IDE1006.severity = error
dotnet_naming_rule.public_names_are_pascal_case.symbols = public_names
dotnet_naming_rule.public_names_are_pascal_case.style = pascal_case
dotnet_naming_rule.public_names_are_pascal_case.severity = error
dotnet_naming_symbols.public_names.applicable_kinds = namespace, class, struct, interface, enum, property, method, field, event, delegate
dotnet_naming_symbols.public_names.applicable_accessibilities = public, protected, protected_internal
dotnet_naming_style.pascal_case.capitalization = pascal_case
";

/// Emit the C# server API. Emits nothing for an API surface without services.
///
/// # Errors
///
/// Returns an error if the API surface does not have the service the templates wrap.
pub fn emit(api: &ApiSurface, _cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    if api.services.is_empty() {
        return Ok(Vec::new());
    }
    let mut env = Environment::new();
    env.set_syntax(
        SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()?,
    );
    let values = context! {
        routes => app_routes::template_values(&api.services)?,
        problems => problem::template_values(),
        problem_content_type => problem::PROBLEM_CONTENT_TYPE,
    };
    TEMPLATES
        .iter()
        .map(|(name, template)| {
            Ok(GeneratedFile {
                path: Path::new(SOURCE_DIR).join(name),
                content: env.render_str(template, &values)?,
                generated_header: true,
            })
        })
        .collect()
}

/// Run the code style analyzers in a build, which is off by default.
///
/// # Errors
///
/// Returns an error if `Directory.Build.props` does not have the text of the alef release this was
/// written for.
pub fn enforce_code_style(files: &mut [GeneratedFile]) -> Result<()> {
    let old = "    <TreatWarningsAsErrors>true</TreatWarningsAsErrors>\n";
    let new = format!("{old}    <EnforceCodeStyleInBuild>true</EnforceCodeStyleInBuild>\n");
    super::rewrite::replace_exactly(files, Path::new(BUILD_PROPS), old, &new, 1)
}

/// Add the naming rule to the scaffolded `.editorconfig`.
pub fn add_naming_rule(files: &mut [GeneratedFile]) {
    let editorconfig = PathBuf::from(EDITORCONFIG);
    for file in files.iter_mut().filter(|file| file.path == editorconfig) {
        file.content.push_str(NAMING_RULE);
    }
}

#[cfg(test)]
mod tests {
    use super::{BUILD_PROPS, EDITORCONFIG, NAMING_RULE, SOURCE_DIR, add_naming_rule, emit, enforce_code_style};
    use crate::config::HttpExtensionConfig;
    use crate::emit::app_routes::test_support::surface;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::NewAlefConfig;
    use alef::core::ir::ApiSurface;
    use std::path::{Path, PathBuf};

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const EDITORCONFIG_FILE: &str = include_str!("../../../../packages/csharp/.editorconfig");
    const PROJECT: &str = include_str!("../../../../packages/csharp/Spikard/Spikard.csproj");
    const REPLACED: [(&str, &str); 2] = [
        ("App.cs", include_str!("../../../../packages/csharp/src/Spikard/App.cs")),
        (
            "ServiceNativeMethods.cs",
            include_str!("../../../../packages/csharp/src/Spikard/ServiceNativeMethods.cs"),
        ),
    ];

    fn rendered(name: &str) -> String {
        let files = emit(&surface(&["get", "post"]), &HttpExtensionConfig::default()).unwrap();
        assert_eq!(files.len(), 5);
        let path = Path::new(SOURCE_DIR).join(name);
        let file = files.into_iter().find(|file| file.path == path).expect(name);
        assert!(file.generated_header);
        file.content
    }

    /// The names of the public methods and properties of a class.
    fn public_members(source: &str) -> Vec<&str> {
        source
            .lines()
            .filter_map(|line| line.strip_prefix("    public "))
            .map(|line| {
                let end = line.find(['(', '{', '=']).unwrap_or(line.len());
                line[..end].split_whitespace().last().unwrap_or_default()
            })
            .collect()
    }

    #[test]
    fn every_verb_takes_an_async_and_a_sync_handler() {
        let app = rendered("AppService.cs");
        for verb in ["Get", "Post"] {
            for handler in [
                "Func<Request, CancellationToken, Task<Response>>",
                "Func<Request, Response>",
            ] {
                assert!(
                    app.contains(&format!("App {verb}(string path, {handler} handler)")),
                    "{verb} {handler}"
                );
            }
        }
        assert!(
            !app.contains(" Delegate "),
            "a handler of any delegate type fails at run time"
        );
        assert!(
            !app.contains("public int "),
            "a method reports a failure with an exception"
        );
    }

    #[test]
    fn no_public_member_of_app_is_lower_case() {
        let app = rendered("AppService.cs");
        let members = public_members(&app);
        for expected in [
            "Config",
            "Route",
            "Get",
            "StartAsync",
            "RunAsync",
            "StopAsync",
            "DisposeAsync",
        ] {
            assert!(members.contains(&expected), "{expected} is missing in {members:?}");
        }
        for member in members {
            assert!(member.starts_with(char::is_uppercase), "{member}");
        }
    }

    #[test]
    fn every_native_registration_is_declared() {
        let app = rendered("AppService.cs");
        let native = rendered("AppNativeMethods.cs");
        for (at, call) in app.match_indices("NativeMethods.spikard_") {
            let name = app[at + "NativeMethods.".len()..].split('(').next().expect(call);
            assert!(native.contains(&format!(" {name}(")), "{name} has no declaration");
        }
    }

    #[test]
    fn a_registration_passes_the_json_callbacks_before_the_route() {
        let native = rendered("AppNativeMethods.cs");
        let callbacks = "        ulong owner,\n\
                         \x20       delegate* unmanaged[Cdecl]<nint, byte*, byte*> callback,\n\
                         \x20       delegate* unmanaged[Cdecl]<byte*, void> responseFree,\n\
                         \x20       nint context,\n\
                         \x20       delegate* unmanaged[Cdecl]<nint, void> contextFree,\n";
        for (name, last) in [
            ("register_route", "ulong builder"),
            ("get", "[MarshalAs(UnmanagedType.LPUTF8Str)] string path"),
        ] {
            let declaration = format!(" spikard_app_{name}(\n{callbacks}        {last});");
            assert!(native.contains(&declaration), "{name}");
        }
    }

    #[test]
    fn aborted_requests_are_an_error_and_a_second_stop_is_not() {
        let app = rendered("AppService.cs");
        for expected in [
            "const int DrainTimeout = 9;",
            "const int AlreadyStopped = 8;",
            "DrainTimeout => new SpikardException(code, ",
            "return code == AlreadyStopped ? null : EndError(code);",
        ] {
            assert!(app.contains(expected), "{expected}");
        }
    }

    #[test]
    fn a_problem_has_the_registered_code_of_its_status() {
        let exception = rendered("SpikardHttpException.cs");
        assert!(exception.contains(
            "[404] = (\"not_found\", \"https://goldziher.github.io/spikard/errors/not-found\", \"Resource Not Found\"),"
        ));
    }

    #[test]
    fn a_surface_without_services_emits_nothing() {
        let files = emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn the_files_that_replace_alefs_service_wrapper_are_hand_owned_and_empty() {
        let config: NewAlefConfig = toml::from_str(ALEF_TOML).unwrap();
        for (name, content) in REPLACED {
            let path = format!("{SOURCE_DIR}/{name}");
            assert!(config.workspace.ownership.user_owned.contains(&path), "{path}");
            let code: Vec<_> = content
                .lines()
                .filter(|line| !line.is_empty() && !line.starts_with("//"))
                .collect();
            assert!(code.is_empty(), "{path}: {code:?}");
        }
    }

    #[test]
    fn a_build_fails_on_a_public_name_in_lower_case() {
        let file = |path: &str, content: &str| GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: false,
        };
        let mut files = [
            file(BUILD_PROPS, "    <TreatWarningsAsErrors>true</TreatWarningsAsErrors>\n"),
            file(EDITORCONFIG, "root = true\n\n[*.cs]\nindent_size = 4\n"),
        ];
        enforce_code_style(&mut files).unwrap();
        add_naming_rule(&mut files);
        assert!(
            files[0]
                .content
                .contains("<EnforceCodeStyleInBuild>true</EnforceCodeStyleInBuild>")
        );
        assert!(files[1].content.ends_with(NAMING_RULE));
        assert!(
            EDITORCONFIG_FILE.ends_with(NAMING_RULE),
            "alef writes .editorconfig only once, so edit the file too"
        );
        assert!(enforce_code_style(&mut files[1..]).is_err());
    }

    #[test]
    fn the_package_description_names_the_target_framework_of_the_project() {
        let config: toml::Table = toml::from_str(ALEF_TOML).unwrap();
        let framework = PROJECT
            .split_once("<TargetFramework>net")
            .and_then(|(_, rest)| rest.split_once("</TargetFramework>"))
            .map(|(version, _)| version.trim_end_matches(".0"))
            .unwrap();
        let description = config["crates"][0]["readme"]["languages"]["csharp"]["description"]
            .as_str()
            .unwrap();
        assert!(description.contains(&format!(".NET {framework}")), "{description}");
        assert!(!description.contains(".NET 8"), "{description}");
    }
}
