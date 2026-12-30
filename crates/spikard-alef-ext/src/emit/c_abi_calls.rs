//! Repairs of Go and C# calls that do not match the C ABI. Both work around alef 1.5.0.

use alef::core::backend::GeneratedFile;
use alef::core::ir::{ApiSurface, TypeDef, TypeRef};
use anyhow::{Context as _, Result};
use heck::{ToLowerCamelCase as _, ToSnakeCase as _, ToUpperCamelCase as _};

/// The end of a top-level Go function.
const GO_END: &str = "\n}\n";
/// The end of a method of a C# class.
const CSHARP_END: &str = "\n    }\n";

/// The static constructors that have the name of a field, as `(type, method)`.
///
/// The C ABI names a field getter and a method `spikard_<type>_<name>`. alef exports only the getter,
/// which takes a handle, but the Go and C# bindings still call the constructor without one.
fn shadowed_constructors(api: &ApiSurface) -> impl Iterator<Item = (&TypeDef, &str)> {
    api.types.iter().flat_map(|typ| {
        typ.methods
            .iter()
            .filter(move |method| method.receiver.is_none() && typ.fields.iter().any(|field| field.name == method.name))
            .map(move |method| (typ, method.name.as_str()))
    })
}

fn file_named<'a>(files: &'a mut [GeneratedFile], name: &str) -> Option<&'a mut GeneratedFile> {
    files
        .iter_mut()
        .find(|file| file.path.file_name().is_some_and(|found| found == name))
}

/// Remove the member declared by `signature`, from the first line of its doc comment to `end`.
fn remove_member(source: &mut String, signature: &str, comment: &str, end: &str) -> Result<()> {
    let at = source
        .find(signature)
        .with_context(|| format!("no {signature:?}; check whether an alef template changed"))?;
    let mut start = source[..at].rfind('\n').map_or(0, |newline| newline + 1);
    while start > 0 {
        let previous = source[..start - 1].rfind('\n').map_or(0, |newline| newline + 1);
        if !source[previous..start].trim_start().starts_with(comment) {
            break;
        }
        start = previous;
    }
    let mut stop = at
        + source[at..]
            .find(end)
            .with_context(|| format!("no end of {signature:?}"))?
        + end.len();
    stop += usize::from(source[stop..].starts_with('\n'));
    source.replace_range(start..stop, "");
    Ok(())
}

/// Drop from `binding.go` each constructor whose C symbol is a field getter.
///
/// # Errors
///
/// Returns an error if a call of such a symbol is not in a function of the expected form.
pub fn drop_shadowed_go_constructors(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    let Some(binding) = file_named(files, "binding.go") else {
        return Ok(());
    };
    for (typ, method) in shadowed_constructors(api) {
        if binding
            .content
            .contains(&format!("C.spikard_{}_{method}()", typ.name.to_snake_case()))
        {
            let signature = format!("func {}{}()", typ.name, method.to_upper_camel_case());
            remove_member(&mut binding.content, &signature, "//", GO_END)?;
        }
    }
    Ok(())
}

/// Drop from the C# binding each constructor whose C symbol is a field getter.
///
/// # Errors
///
/// Returns an error if the declaration or the wrapper does not have the expected form.
pub fn drop_shadowed_csharp_constructors(api: &ApiSurface, files: &mut [GeneratedFile]) -> Result<()> {
    for (typ, method) in shadowed_constructors(api) {
        let name = format!("{}{}", typ.name, method.to_upper_camel_case());
        let declaration = format!(
            "    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl, EntryPoint = \"spikard_{}_{method}\")]\n\
             \x20   internal static extern ulong {name}();\n",
            typ.name.to_snake_case()
        );
        let Some(native) = file_named(files, "NativeMethods.cs") else {
            return Ok(());
        };
        if !native.content.contains(&declaration) {
            continue;
        }
        native.content = native
            .content
            .replace(&format!("{declaration}\n"), "")
            .replace(&declaration, "");
        let wrapper = file_named(files, "SpikardConverter.cs").context("alef did not emit SpikardConverter.cs")?;
        let signature = format!("public static {} {name}()", typ.name);
        remove_member(&mut wrapper.content, &signature, "///", CSHARP_END)?;
    }
    Ok(())
}

/// Declare a `Copy` struct parameter as the handle that the C ABI takes.
///
/// alef declares it `int` in `NativeMethods.cs`, as it does an enum, and omits `FromJson` and `Free`,
/// which the wrapper calls.
pub fn pass_copy_structs_as_handles(api: &ApiSurface, files: &mut [GeneratedFile]) {
    let Some(native) = file_named(files, "NativeMethods.cs") else {
        return;
    };
    for owner in api.types.iter().filter(|typ| !typ.is_trait) {
        for method in &owner.methods {
            for param in &method.params {
                let TypeRef::Named(name) = &param.ty else {
                    continue;
                };
                if !api.types.iter().any(|typ| typ.is_copy && typ.name == *name) {
                    continue;
                }
                let entry = format!("spikard_{}_{}", owner.name.to_snake_case(), method.name);
                pass_as_handle(&mut native.content, &entry, &param.name.to_lower_camel_case(), name);
            }
        }
    }
}

fn pass_as_handle(source: &mut String, entry: &str, param: &str, type_name: &str) {
    let attribute = |symbol: &str| {
        format!("    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl, EntryPoint = \"{symbol}\")]\n")
    };
    let Some(start) = source.find(&attribute(entry)) else {
        return;
    };
    let Some(length) = source[start..].find(");") else {
        return;
    };
    let block = &source[start..start + length];
    let narrow = format!(" int {param}");
    let Some(at) = block.find(&narrow) else {
        return;
    };
    let at = start + at;
    source.replace_range(at..at + narrow.len(), &format!(" ulong {param}"));

    if source.contains(&format!(" {type_name}FromJson(")) {
        return;
    }
    let symbol = format!("spikard_{}", type_name.to_snake_case());
    let declarations = format!(
        "{}    internal static extern ulong {type_name}FromJson([MarshalAs(UnmanagedType.LPUTF8Str)] string json);\n\n\
         {}    internal static extern void {type_name}Free(ulong ptr);\n\n",
        attribute(&format!("{symbol}_from_json")),
        attribute(&format!("{symbol}_free")),
    );
    source.insert_str(start, &declarations);
}

#[cfg(test)]
mod tests {
    use super::{drop_shadowed_csharp_constructors, drop_shadowed_go_constructors, pass_copy_structs_as_handles};
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::{ApiSurface, FieldDef, MethodDef, ParamDef, TypeDef, TypeRef};
    use std::path::PathBuf;

    fn surface() -> ApiSurface {
        let mut api = ApiSurface::default();
        api.types.push(TypeDef {
            name: "ServerConfig".to_owned(),
            fields: vec![FieldDef {
                name: "development".to_owned(),
                ..FieldDef::default()
            }],
            methods: vec![MethodDef {
                name: "development".to_owned(),
                is_static: true,
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        });
        api.types.push(TypeDef {
            name: "RouteBuilder".to_owned(),
            methods: vec![MethodDef {
                name: "multipart".to_owned(),
                params: vec![ParamDef {
                    name: "multipart".to_owned(),
                    ty: TypeRef::Named("MultipartConfig".to_owned()),
                    ..ParamDef::default()
                }],
                ..MethodDef::default()
            }],
            ..TypeDef::default()
        });
        api.types.push(TypeDef {
            name: "MultipartConfig".to_owned(),
            is_copy: true,
            ..TypeDef::default()
        });
        api
    }

    fn file(path: &str, content: &str) -> GeneratedFile {
        GeneratedFile {
            path: PathBuf::from(path),
            content: content.to_owned(),
            generated_header: true,
        }
    }

    #[test]
    fn drops_the_go_constructor_and_its_comment() {
        let mut files = [file(
            "packages/go/binding.go",
            "// Kept.\nfunc Kept() {\n}\n\n// Development settings.\n//\nfunc ServerConfigDevelopment() *ServerConfig {\n\
             \tptr := C.spikard_server_config_development()\n}\n\nfunc Next() {\n}\n",
        )];

        drop_shadowed_go_constructors(&surface(), &mut files).expect("known alef output");

        assert_eq!(files[0].content, "// Kept.\nfunc Kept() {\n}\n\nfunc Next() {\n}\n");
    }

    #[test]
    fn drops_the_csharp_constructor_and_its_declaration() {
        let attribute = "    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl, EntryPoint = \
                         \"spikard_server_config_development\")]\n";
        let mut files = [
            file(
                "NativeMethods.cs",
                &format!("{attribute}    internal static extern ulong ServerConfigDevelopment();\n\n}}\n"),
            ),
            file(
                "SpikardConverter.cs",
                "class C\n{\n    /// <summary>\n    /// </summary>\n    public static ServerConfig ServerConfigDevelopment()\n\
                 \x20   {\n        return null;\n    }\n\n}\n",
            ),
        ];

        drop_shadowed_csharp_constructors(&surface(), &mut files).expect("known alef output");

        assert_eq!(files[0].content, "}\n");
        assert_eq!(files[1].content, "class C\n{\n}\n");
    }

    #[test]
    fn declares_a_copy_struct_parameter_as_a_handle() {
        let mut files = [file(
            "NativeMethods.cs",
            "    [DllImport(LibName, CallingConvention = CallingConvention.Cdecl, EntryPoint = \
             \"spikard_route_builder_multipart\")]\n    internal static extern ulong RouteBuilderMultipart(\n\
             \x20       ulong handle,\n        int multipart\n    );\n",
        )];

        pass_copy_structs_as_handles(&surface(), &mut files);

        let content = &files[0].content;
        assert!(content.contains("        ulong multipart\n"), "{content}");
        assert!(content.contains(" MultipartConfigFromJson("), "{content}");
        assert!(content.contains(" MultipartConfigFree(ulong ptr);"), "{content}");
    }
}
