//! The `App` of the bindings that call the registration functions of the C ABI: Go and C#.
//!
//! alef renders wrappers without the `context_free` argument that [`super::ffi`] adds to those functions,
//! and writes them in a stage that calls no extension hook. This module renders the same wrappers,
//! passes the destructor, and adds the result under other file names. Hand-owned files without code take
//! the place of alef's; `[workspace.ownership]` in `alef.toml` lists them, so alef does not write them.
//!
//! The wrappers release a handler only when the C library calls the destructor: after the last running
//! call, and also after a failed registration.

use super::rewrite::replace_exactly;
use super::service_api::render_file;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::{Context as _, Result};

const GO_FILES: [(&str, &str); 1] = [("service.go", "server.go")];
const CSHARP_FILES: [(&str, &str); 2] = [
    ("App.cs", "AppService.cs"),
    ("ServiceNativeMethods.cs", "AppNativeMethods.cs"),
];

/// How often a text occurs in alef's file.
#[derive(Clone, Copy)]
enum Count {
    Once,
    /// Once for each function that registers a handler.
    Registrations,
    /// Once for each registration that fixes the method and takes the path.
    Variants,
}

/// A text of alef's file, its replacement, and how often it occurs.
type Rewrite = (&'static str, &'static str, Count);

const GO_IMPORT_C: &str = "*/\nimport \"C\"\n";
const GO_IMPORT_C_WITH_DESTRUCTOR: &str = "\
extern void service_handler_context_free(void* ctx);
typedef void (*ServiceHandlerContextFreePtr)(void*);
static inline ServiceHandlerContextFreePtr get_service_handler_context_free(void) {
  return (ServiceHandlerContextFreePtr)service_handler_context_free;
}
*/
import \"C\"
";

const GO_RESPONSE_FREE: &str = "//export service_handler_response_free\n";
const GO_CONTEXT_FREE: &str = "\
// service_handler_context_free removes the handler of a route. The library calls it once for each
// registration: after the last call of the handler, or when the registration fails.
//
//export service_handler_context_free
func service_handler_context_free(ctx unsafe.Pointer) {
\tunregisterHandler(uintptr(ctx))
}

//export service_handler_response_free
";

/// The comment block that repeats the C declarations. It names functions the library does not have.
const GO_DECLARATIONS_START: &str = "// ──────────────────────────────────────────── Service Definitions ──\n";
const GO_DECLARATIONS_END: &str = "// ──────────────────────────────────────────── Handler Registry ──\n";

/// The library keeps the last error per thread, so the goroutine stays on the thread of the call until
/// it has read the error.
const GO_REWRITES: &[Rewrite] = &[
    (GO_IMPORT_C, GO_IMPORT_C_WITH_DESTRUCTOR, Count::Once),
    (GO_RESPONSE_FREE, GO_CONTEXT_FREE, Count::Once),
    ("\t\"net\"\n", "\t\"net\"\n\t\"runtime\"\n", Count::Once),
    (
        "\tctxID := registerHandler(handler)\n",
        "\truntime.LockOSThread()\n\tdefer runtime.UnlockOSThread()\n\tctxID := registerHandler(handler)\n",
        Count::Registrations,
    ),
    (
        "\t\tunsafe.Pointer(ctxID),\n",
        "\t\tunsafe.Pointer(ctxID),\n\t\tC.get_service_handler_context_free(),\n",
        Count::Registrations,
    ),
    ("\t\tunregisterHandler(ctxID)\n", "", Count::Registrations),
    (
        "fmt.Errorf(\"registration failed: error code %d\", ret)",
        "wrapLastError(\"register route\")",
        Count::Registrations,
    ),
    (
        "\tnew_owner := C.",
        "\truntime.LockOSThread()\n\tdefer runtime.UnlockOSThread()\n\tnew_owner := C.",
        Count::Once,
    ),
    (
        "errors.New(\"configurator failed\")",
        "wrapLastError(\"configure app\")",
        Count::Once,
    ),
    (
        "\tret := C.spikard_app_ep_run(\n",
        "\truntime.LockOSThread()\n\tdefer runtime.UnlockOSThread()\n\tret := C.spikard_app_ep_run(\n",
        Count::Once,
    ),
    (
        "fmt.Errorf(\"run failed: error code %d\", ret)",
        "wrapLastError(\"run app\")",
        Count::Once,
    ),
];

const CSHARP_APP_REWRITES: &[Rewrite] = &[
    (
        "    private readonly Dictionary<IntPtr, GCHandle> _registeredCallbacks = new();\n",
        "",
        Count::Once,
    ),
    (
        "    private static readonly NativeMethods.HandlerResponseFree _handlerResponseFree = FreeHandlerResponse;\n",
        "    private static readonly NativeMethods.HandlerResponseFree _handlerResponseFree = FreeHandlerResponse;\n    \
         private static readonly NativeMethods.HandlerContextFree _handlerContextFree = FreeHandlerContext;\n",
        Count::Once,
    ),
    (
        "                _handlerResponseFree,\n                ctx",
        "                _handlerResponseFree,\n                ctx,\n                _handlerContextFree",
        Count::Registrations,
    ),
    (
        "\
        if (result == 0) {
            // Keep the GCHandle alive for the lifetime of the registration
            lock (_registeredCallbacks) {
                _registeredCallbacks[ctx] = handle;
            }
        } else {
            handle.Free();
        }
        return result;
",
        CSHARP_REGISTRATION_RESULT,
        Count::Once,
    ),
    (
        "\
        if (result == 0) {
            lock (_registeredCallbacks) {
                _registeredCallbacks[ctx] = handle;
            }
        } else {
            handle.Free();
        }
        return result;
",
        CSHARP_REGISTRATION_RESULT,
        Count::Variants,
    ),
    (
        "\
        _safeHandle.Dispose();
        // Clean up all registered callbacks for this instance
        lock (_registeredCallbacks) {
            var keys = _registeredCallbacks.Keys.ToList();
            foreach (var key in keys) {
                var handle = _registeredCallbacks[key];
                handle.Free();
                _registeredCallbacks.Remove(key);
            }
        }
",
        "\
        // The library frees each handler through FreeHandlerContext. A server that still runs uses them.
        _safeHandle.Dispose();
",
        Count::Once,
    ),
    (
        "\
    /// <summary>
    /// Releases a response allocated by <see cref=\"HandlerTrampoline\"/>.
",
        "\
    /// <summary>
    /// Releases the handler of a route. The library calls it once for each registration: after the last
    /// call of the handler, or when the registration fails.
    /// </summary>
    private static void FreeHandlerContext(IntPtr ctx) {
        GCHandle.FromIntPtr(ctx).Free();
    }

    /// <summary>
    /// Releases a response allocated by <see cref=\"HandlerTrampoline\"/>.
",
        Count::Once,
    ),
];

/// The library has released the handler when the result is not 0.
const CSHARP_REGISTRATION_RESULT: &str = "\
        if (result != 0) {
            throw ResolveLastError();
        }
        return result;
";

const CSHARP_NATIVE_REWRITES: &[Rewrite] = &[
    (
        "    public delegate void HandlerResponseFree(IntPtr responsePtr);\n",
        "    public delegate void HandlerResponseFree(IntPtr responsePtr);

    /// <summary>
    /// Releases the context of a registration.
    /// </summary>
    [UnmanagedFunctionPointer(CallingConvention.Cdecl)]
    public delegate void HandlerContextFree(IntPtr ctx);
",
        Count::Once,
    ),
    (
        "        HandlerResponseFree responseFree,\n        IntPtr ctx",
        "        HandlerResponseFree responseFree,\n        IntPtr ctx,\n        HandlerContextFree contextFree",
        Count::Registrations,
    ),
];

/// Add the adapted service wrappers of `language` to `files`.
///
/// Does nothing for another language or for an API surface without services.
///
/// # Errors
///
/// Returns an error if alef renders the wrappers in a form a rewrite does not recognize.
pub fn transform(api: &ApiSurface, language: Language, files: &mut Vec<GeneratedFile>) -> Result<()> {
    let names: &[(&str, &str)] = match language {
        Language::Go => &GO_FILES,
        Language::Csharp => &CSHARP_FILES,
        _ => return Ok(()),
    };
    if api.services.is_empty() {
        return Ok(());
    }
    for (alef_name, name) in names {
        files.push(adapt(api, render_file(api, language, alef_name)?, name)?);
    }
    Ok(())
}

/// Pass the destructor in alef's `file` and give the file the name `name`.
fn adapt(api: &ApiSurface, file: GeneratedFile, name: &str) -> Result<GeneratedFile> {
    let rewrites = match name {
        "server.go" => GO_REWRITES,
        "AppService.cs" => CSHARP_APP_REWRITES,
        _ => CSHARP_NATIVE_REWRITES,
    };
    let registrations = || api.services.iter().flat_map(|service| &service.registrations);
    let variants = registrations()
        .map(|registration| registration.variants.len())
        .sum::<usize>();
    let path = file.path.clone();
    let mut files = [file];
    for (old, new, count) in rewrites {
        let count = match count {
            Count::Once => 1,
            Count::Variants => variants,
            Count::Registrations => registrations().count() + variants,
        };
        replace_exactly(&mut files, &path, old, new, count)?;
    }
    let [mut file] = files;
    if name == "server.go" {
        file.content = drop_declarations(&file.content)
            .with_context(|| format!("{}: no comment with the C declarations", path.display()))?;
    }
    file.path.set_file_name(name);
    Ok(file)
}

fn drop_declarations(source: &str) -> Option<String> {
    let start = source.find(GO_DECLARATIONS_START)?;
    let end = start + source[start..].find(GO_DECLARATIONS_END)?;
    Some(format!("{}{}", &source[..start], &source[end..]))
}

#[cfg(test)]
mod tests {
    use super::{CSHARP_FILES, GO_FILES, adapt, transform};
    use crate::emit::ffi::hide_consuming_entrypoints;
    use crate::emit::ffi::tests::service_surface;
    use crate::emit::service_api::{crate_config, render_named};
    use alef::core::backend::GeneratedFile;
    use alef::core::config::Language;
    use alef::core::ir::ApiSurface;
    use std::path::Path;

    const ALEF_TOML: &str = include_str!("../../../../alef.toml");
    const PLACEHOLDERS: [(&str, &str); 4] = [
        (
            "crates/spikard-ffi/src/service.rs",
            include_str!("../../../spikard-ffi/src/service.rs"),
        ),
        (
            "packages/go/service.go",
            include_str!("../../../../packages/go/service.go"),
        ),
        (
            "packages/csharp/src/Spikard/App.cs",
            include_str!("../../../../packages/csharp/src/Spikard/App.cs"),
        ),
        (
            "packages/csharp/src/Spikard/ServiceNativeMethods.cs",
            include_str!("../../../../packages/csharp/src/Spikard/ServiceNativeMethods.cs"),
        ),
    ];

    /// The adapted files of `language` for a service with one builder and one path registration.
    fn adapted(language: Language, names: &[(&str, &str)]) -> Vec<GeneratedFile> {
        let mut api = service_surface();
        hide_consuming_entrypoints(&mut api);
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        names
            .iter()
            .map(|(alef_name, name)| {
                let file = render_named(&api, language, &config, alef_name).unwrap();
                adapt(&api, file, name).unwrap()
            })
            .collect()
    }

    #[test]
    fn go_passes_the_destructor_and_removes_the_handler_only_there() {
        let files = adapted(Language::Go, &GO_FILES);
        assert_eq!(files[0].path, Path::new("packages/go/server.go"));
        let source = &files[0].content;
        let call = "C.get_service_handler_response_free(),\n\t\tunsafe.Pointer(ctxID),\n\t\tC.get_service_handler_context_free(),\n";
        assert_eq!(source.matches(call).count(), 2, "{source}");
        assert_eq!(source.matches("unregisterHandler(").count(), 2, "{source}");
        assert!(source.contains("\tunregisterHandler(uintptr(ctx))\n"));
        assert_eq!(
            source
                .matches("extern void service_handler_context_free(void* ctx);")
                .count(),
            1
        );
    }

    #[test]
    fn go_reports_the_last_error_on_the_thread_of_the_call() {
        let source = &adapted(Language::Go, &GO_FILES)[0].content;
        assert_eq!(source.matches("wrapLastError(\"register route\")").count(), 2);
        assert_eq!(source.matches("wrapLastError(").count(), 4);
        assert_eq!(source.matches("\truntime.LockOSThread()\n").count(), 4);
        assert!(!source.contains("error code %d"), "{source}");
    }

    #[test]
    fn go_names_no_router_entrypoint() {
        let source = &adapted(Language::Go, &GO_FILES)[0].content;
        assert!(
            !source.to_lowercase().replace('_', "").contains("intorouter"),
            "{source}"
        );
        assert!(!source.contains("// extern "), "{source}");
        assert!(source.contains("type HandlerFunc func([]byte) ([]byte, error)"));
    }

    #[test]
    fn csharp_frees_a_handler_in_the_destructor_or_when_the_call_did_not_happen() {
        let files = adapted(Language::Csharp, &CSHARP_FILES);
        assert_eq!(files[0].path, Path::new("packages/csharp/src/Spikard/AppService.cs"));
        let app = &files[0].content;
        assert_eq!(
            app.matches("ctx,\n                _handlerContextFree,\n").count(),
            2,
            "{app}"
        );
        assert!(!app.contains("_registeredCallbacks"), "{app}");
        assert_eq!(app.matches("GCHandle.FromIntPtr(ctx).Free();").count(), 1);
        assert_eq!(app.matches("handle.Free();").count(), 2);
        assert_eq!(
            app.matches("} catch {\n            handle.Free();\n            throw;\n")
                .count(),
            2
        );
        assert_eq!(
            app.matches("if (result != 0) {\n            throw ResolveLastError();")
                .count(),
            2
        );
        assert!(app.contains("private static Exception ResolveLastError()"));
    }

    #[test]
    fn csharp_declares_the_destructor_after_the_context() {
        let files = adapted(Language::Csharp, &CSHARP_FILES);
        let native = &files[1].content;
        assert_eq!(
            files[1].path,
            Path::new("packages/csharp/src/Spikard/AppNativeMethods.cs")
        );
        assert_eq!(
            native
                .matches("        IntPtr ctx,\n        HandlerContextFree contextFree,\n")
                .count(),
            2,
            "{native}"
        );
        assert_eq!(
            native
                .matches("public delegate void HandlerContextFree(IntPtr ctx);")
                .count(),
            1
        );
    }

    #[test]
    fn a_wrapper_with_another_number_of_registrations_is_an_error() {
        let mut api = service_surface();
        let config = crate_config(ALEF_TOML, &api.crate_name).unwrap();
        let file = render_named(&api, Language::Go, &config, "service.go").unwrap();
        api.services[0].registrations[0].variants.clear();
        assert!(adapt(&api, file, "server.go").is_err());
    }

    #[test]
    fn other_languages_and_an_empty_surface_are_unchanged() {
        let mut files = Vec::new();
        transform(&service_surface(), Language::Python, &mut files).unwrap();
        transform(&ApiSurface::default(), Language::Go, &mut files).unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn alef_writes_none_of_the_replaced_files() {
        let config: toml::Value = toml::from_str(ALEF_TOML).unwrap();
        let owned = config["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        for (path, source) in PLACEHOLDERS {
            assert!(owned.iter().any(|entry| entry.as_str() == Some(path)), "{path}");
            assert!(
                source
                    .lines()
                    .all(|line| line.is_empty() || line.starts_with("//") || line == "package spikard"),
                "{path} holds code"
            );
        }
    }
}
