//! Ruby (magnus) emission for HTTP extension: ergonomic App layer and error classes.

use crate::config::HttpExtensionConfig;
use crate::emit::rewrite::replace_exactly;
use crate::emit::service_api;
use alef::core::backend::GeneratedFile;
use alef::core::config::Language;
use alef::core::ir::ApiSurface;
use anyhow::Result;
use heck::ToUpperCamelCase;
use minijinja::{Environment, context};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

fn make_env() -> Environment<'static> {
    let mut env = Environment::new();
    env.set_syntax(
        minijinja::syntax::SyntaxConfig::builder()
            .trim_blocks(true)
            .lstrip_blocks(true)
            .keep_trailing_newline(true)
            .build()
            .expect("valid whitespace syntax config"),
    );
    env.add_template_owned(
        "service_rb_error_base_class.rb.jinja".to_owned(),
        include_str!("../templates/magnus/service_rb_error_base_class.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "service_rb_error_subclass.rb.jinja".to_owned(),
        include_str!("../templates/magnus/service_rb_error_subclass.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "app.rb.jinja".to_owned(),
        include_str!("../templates/magnus/app.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "params.rb.jinja".to_owned(),
        include_str!("../templates/magnus/params.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "introspection.rb.jinja".to_owned(),
        include_str!("../templates/magnus/introspection.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env
}

fn render(env: &Environment<'static>, name: &str, ctx: minijinja::Value) -> String {
    env.get_template(name)
        .expect("template must exist")
        .render(ctx)
        .unwrap_or_default()
}

fn format_ruby_comment(text: &str, indent: usize) -> String {
    let trimmed = text.trim();
    let pad = " ".repeat(indent);
    if trimmed.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for line in trimmed.lines() {
        out.push_str(&pad);
        if line.trim().is_empty() {
            out.push_str("#\n");
        } else {
            out.push_str("# ");
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Indent every non-blank line of `s` by `n` spaces, leaving blank lines empty
/// (so no trailing whitespace is emitted). Used to nest col-0 class templates
/// inside the `module {Crate}` / `module Errors` wrapper.
fn indent_block(s: &str, n: usize) -> String {
    let pad = " ".repeat(n);
    let mut out = String::new();
    for line in s.split_inclusive('\n') {
        match line.strip_suffix('\n') {
            Some("") => out.push('\n'),
            Some(content) => {
                out.push_str(&pad);
                out.push_str(content);
                out.push('\n');
            }
            None if line.is_empty() => {}
            None => {
                out.push_str(&pad);
                out.push_str(line);
            }
        }
    }
    out
}

fn gen_error_classes(env: &Environment<'static>, api: &ApiSurface, cfg: &HttpExtensionConfig) -> String {
    if cfg.error_types.is_empty() {
        return String::new();
    }

    let crate_module = api.crate_name.to_upper_camel_case();
    let mut out = String::from("# frozen_string_literal: true\n\n");
    let _ = writeln!(out, "module {crate_module}");
    out.push_str("  module Errors\n");
    out.push_str(&indent_block(
        &render(env, "service_rb_error_base_class.rb.jinja", context! {}),
        4,
    ));

    for error in &cfg.error_types {
        let http_status = error.http_status.as_u16();
        let problem_details_type = error
            .problem_details_type
            .as_deref()
            .map_or_else(|| "nil".to_string(), |s| format!("\"{s}\""));
        let doc_comment = format_ruby_comment(&error.doc, 2);
        out.push('\n');
        out.push_str(&indent_block(
            &render(
                env,
                "service_rb_error_subclass.rb.jinja",
                context! {
                    class_name => &error.name,
                    http_status => http_status,
                    problem_details_type => problem_details_type,
                    doc_comment => doc_comment,
                },
            ),
            4,
        ));
    }

    out.push_str("  end\n");
    out.push_str("end\n");
    out
}

fn emit_ergonomic(env: &Environment<'static>) -> Vec<GeneratedFile> {
    let mut files = Vec::new();

    let app_content = render(env, "app.rb.jinja", context! {});
    files.push(GeneratedFile {
        path: PathBuf::from("packages/ruby/lib/spikard/app.rb"),
        content: app_content,
        generated_header: true,
    });

    let params_content = render(env, "params.rb.jinja", context! {});
    files.push(GeneratedFile {
        path: PathBuf::from("packages/ruby/lib/spikard/params.rb"),
        content: params_content,
        generated_header: true,
    });

    let introspection_content = render(env, "introspection.rb.jinja", context! {});
    files.push(GeneratedFile {
        path: PathBuf::from("packages/ruby/lib/spikard/introspection.rb"),
        content: introspection_content,
        generated_header: true,
    });

    files
}

/// The directory of the native extension sources.
const NATIVE_SOURCE_DIR: &str = "packages/ruby/ext/spikard_rb/src";

/// The native functions alef registers for the service entrypoints.
const ENTRYPOINTS: &[&str] = &["app_run", "app_into_router"];

/// The start of each entrypoint in the text alef renders.
const ALEF_OWNER: &str = r#"    let mut owner = spikard::App::new();

    let ruby = Ruby::get().expect("function! macro callbacks run on a Ruby thread");
"#;

/// The replacement for [`ALEF_OWNER`].
const CONFIGURED_OWNER: &str = r#"    let ruby = Ruby::get().expect("function! macro callbacks run on a Ruby thread");

    let (mut owner, registrations) = entrypoint_arguments(&ruby, args)?;
"#;

/// The last import in the text alef renders. The conversion helpers follow it.
const ALEF_LAST_IMPORT: &str = "use std::sync::Arc;";

/// The Rust helpers that read the server configuration. This is plain Rust, not rendered.
const CONFIG_HELPERS: &str = include_str!("../templates/magnus/service_config.rs.jinja");

/// Make the service entrypoints accept a server configuration as an optional second argument.
///
/// It stays optional because `service.rb`, which alef writes in a stage no hook reaches, passes only
/// the registrations.
fn accept_server_config(files: &mut [GeneratedFile]) -> Result<()> {
    let source = Path::new(NATIVE_SOURCE_DIR);
    let service = source.join(service_api::SERVICE_FILE);
    let library = source.join("lib.rs");

    let imports = format!("{ALEF_LAST_IMPORT}\n\n{CONFIG_HELPERS}");
    replace_exactly(files, &service, ALEF_LAST_IMPORT, &imports, 1)?;
    replace_exactly(files, &service, ALEF_OWNER, CONFIGURED_OWNER, ENTRYPOINTS.len())?;
    for entrypoint in ENTRYPOINTS {
        replace_exactly(
            files,
            &service,
            &format!("pub fn {entrypoint}(registrations: Value)"),
            &format!(
                "///\n/// `args` holds the registrations and an optional server configuration.\n\
                 pub fn {entrypoint}(args: &[Value])"
            ),
            1,
        )?;
        replace_exactly(
            files,
            &library,
            &format!("function!(service::{entrypoint}, 1)"),
            &format!("function!(service::{entrypoint}, -1)"),
            1,
        )?;
    }
    Ok(())
}

/// Rewrite the Ruby bindings.
///
/// Compiles the service glue from [`service_api::SERVICE_FILE`] (see [`service_api::take_over`]) and
/// makes its entrypoints apply the server configuration. Does nothing for an API surface without
/// services.
///
/// # Errors
///
/// Returns an error if the service glue cannot be rendered or `lib.rs` has an unexpected form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    service_api::take_over(api, Language::Ruby, files)?;
    accept_server_config(files)
}

/// Emit Ruby HTTP extension files.
///
/// # Errors
///
/// Returns an error if template rendering fails.
pub fn emit(api: &ApiSurface, cfg: &HttpExtensionConfig) -> Result<Vec<GeneratedFile>> {
    let env = make_env();
    let mut files = Vec::new();

    files.extend(emit_ergonomic(&env));

    let errors_content = gen_error_classes(&env, api, cfg);
    if !errors_content.is_empty() {
        files.push(GeneratedFile {
            path: PathBuf::from("packages/ruby/lib/spikard/errors.rb"),
            content: errors_content,
            generated_header: true,
        });
    }

    Ok(files)
}

/// Ruby impl files that reopen the native `Spikard::App` class and call
/// runtime-only native methods. Steep type-checks against RBS and cannot see the
/// native surface, so every one of them yields false positives; they must be
/// steered to their RBS coverage via Steep `ignore` directives.
///
/// `service.rb` is emitted by alef core's magnus backend; the remaining four are
/// emitted by this extension (see [`emit`]). Hardcoding spikard's paths here is
/// intentional — this extension is spikard-specific.
const STEEP_IGNORED_IMPL_FILES: &[&str] = &[
    "lib/spikard/service.rb",
    "lib/spikard/app.rb",
    "lib/spikard/params.rb",
    "lib/spikard/introspection.rb",
    "lib/spikard/errors.rb",
];

/// Anchor line the alef ruby scaffold already emits in the `Steepfile`. The impl
/// ignores are inserted immediately after it so they sit inside the `target :lib`
/// block alongside the scaffold's own `native.rb` ignore.
const STEEP_NATIVE_IGNORE: &str = "  ignore \"lib/spikard/native.rb\"\n";

/// Extend the alef-scaffolded `packages/ruby/Steepfile` so Steep ignores the five
/// generated impl files in addition to the scaffold's `native.rb`.
///
/// Runs from [`crate::HttpExtension::transform_scaffold_files`]. The alef ruby
/// scaffold owns the `Steepfile` and only ignores `native.rb`; the scaffold is
/// project-agnostic and cannot hardcode spikard's impl filenames, so this
/// spikard-specific extension appends them. Idempotent: a `Steepfile` already
/// carrying the impl ignores is left untouched.
pub fn wire_steep_ignores(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        if file.path.file_name().and_then(|n| n.to_str()) != Some("Steepfile") {
            continue;
        }
        if file.content.contains(STEEP_IGNORED_IMPL_FILES[0]) {
            return;
        }
        let Some(anchor_end) = file
            .content
            .find(STEEP_NATIVE_IGNORE)
            .map(|pos| pos + STEEP_NATIVE_IGNORE.len())
        else {
            continue;
        };
        let mut additions = String::new();
        for path in STEEP_IGNORED_IMPL_FILES {
            let _ = writeln!(additions, "  ignore \"{path}\"");
        }
        file.content.insert_str(anchor_end, &additions);
    }
}

#[cfg(test)]
mod tests {
    use super::{ENTRYPOINTS, NATIVE_SOURCE_DIR, accept_server_config, emit, transform};
    use crate::config::HttpExtensionConfig;
    use crate::emit::service_api::SERVICE_FILE;
    use alef::cli::registry::try_get_backend;
    use alef::core::backend::GeneratedFile;
    use alef::core::config::{Language, NewAlefConfig};
    use alef::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ServiceDef, TypeRef};
    use std::path::Path;

    const LIBRARY: &str = r#"    module.define_module_function("app_run", function!(service::app_run, 1))?;
    module.define_module_function("app_into_router", function!(service::app_into_router, 1))?;
"#;

    fn entrypoint(method: &str, kind: EntrypointKind, is_async: bool) -> EntrypointDef {
        EntrypointDef {
            method: method.to_owned(),
            kind,
            is_async,
            params: Vec::new(),
            return_type: TypeRef::Unit,
            error_type: None,
            doc: String::new(),
        }
    }

    /// The service glue as alef renders it, before any rewrite.
    fn alef_service() -> String {
        let api = ApiSurface {
            crate_name: "spikard".to_owned(),
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: MethodDef {
                    name: "new".to_owned(),
                    is_static: true,
                    ..MethodDef::default()
                },
                configurators: Vec::new(),
                registrations: Vec::new(),
                entrypoints: vec![
                    entrypoint("run", EntrypointKind::Run, true),
                    entrypoint("into_router", EntrypointKind::Finalize, false),
                ],
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        };
        let config: NewAlefConfig = toml::from_str(include_str!("../../../../alef.toml")).unwrap();
        let config = config
            .resolve()
            .unwrap()
            .into_iter()
            .find(|config| config.name == api.crate_name)
            .unwrap();
        try_get_backend(Language::Ruby)
            .unwrap()
            .generate_service_api(&api, &config)
            .unwrap()
            .into_iter()
            .find(|file| file.path == Path::new(NATIVE_SOURCE_DIR).join("service.rs"))
            .unwrap()
            .content
    }

    fn native_sources(service: String) -> Vec<GeneratedFile> {
        [("lib.rs", LIBRARY.to_owned()), (SERVICE_FILE, service)]
            .into_iter()
            .map(|(name, content)| GeneratedFile {
                path: Path::new(NATIVE_SOURCE_DIR).join(name),
                content,
                generated_header: true,
            })
            .collect()
    }

    #[test]
    fn every_entrypoint_applies_the_server_configuration() {
        let mut files = native_sources(alef_service());
        accept_server_config(&mut files).unwrap();

        let library = &files[0].content;
        let service = &files[1].content;
        for entrypoint in ENTRYPOINTS {
            assert_eq!(
                library
                    .matches(&format!("function!(service::{entrypoint}, -1)"))
                    .count(),
                1
            );
            assert_eq!(
                service
                    .matches(&format!("pub fn {entrypoint}(args: &[Value]) -> "))
                    .count(),
                1
            );
        }
        assert_eq!(
            service
                .matches("let (mut owner, registrations) = entrypoint_arguments(&ruby, args)?;")
                .count(),
            2
        );
        assert_eq!(service.matches("let mut owner = spikard::App::new();").count(), 0);
        assert_eq!(service.matches("fn entrypoint_arguments(").count(), 1);
    }

    #[test]
    fn an_unknown_entrypoint_form_stops_generation() {
        let service = alef_service().replace("pub fn app_run(registrations: Value)", "pub fn app_run(items: Value)");
        let error = accept_server_config(&mut native_sources(service)).unwrap_err();
        assert!(
            error
                .to_string()
                .contains("expected 1 occurrences of \"pub fn app_run(registrations: Value)\", found 0")
        );
    }

    #[test]
    fn a_surface_without_services_changes_nothing() {
        let mut files = native_sources(String::new());
        transform(&ApiSurface::default(), &mut files).unwrap();
        assert_eq!(files[0].content, LIBRARY);
        assert_eq!(files[1].content, "");
    }

    #[test]
    fn the_ergonomic_app_passes_its_configuration_to_every_entrypoint() {
        let files = emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap();
        let app = files
            .iter()
            .find(|file| file.path == Path::new("packages/ruby/lib/spikard/app.rb"))
            .unwrap();
        for entrypoint in ENTRYPOINTS {
            assert_eq!(
                app.content
                    .matches(&format!("Spikard.{entrypoint}(@registrations, @config)"))
                    .count(),
                1
            );
        }
    }
}
