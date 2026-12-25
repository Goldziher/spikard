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
    env.add_template_owned(
        "app.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/app.rbs.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "params.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/params.rbs.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "introspection.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/introspection.rbs.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "errors.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/errors.rbs.jinja").to_owned(),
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

/// The verb methods of `Spikard::App`, and whether each accepts a body class.
const VERBS: &[(&str, bool)] = &[
    ("get", false),
    ("post", true),
    ("put", true),
    ("patch", true),
    ("delete", true),
    ("head", false),
    ("options", false),
    ("trace", false),
    ("connect", false),
];

/// Render the RBS signatures of the files this extension emits into `lib/spikard`.
///
/// alef declares the native classes in `sig/types.rbs`. It also declares `App` there, so
/// `sig/app.rbs` adds only methods which that declaration does not have.
fn emit_signatures(env: &Environment<'static>, api: &ApiSurface, cfg: &HttpExtensionConfig) -> Vec<GeneratedFile> {
    let verbs: Vec<_> = VERBS
        .iter()
        .map(|(name, body)| context! { name => name, body => body })
        .collect();
    let mut signatures = vec![
        ("app", render(env, "app.rbs.jinja", context! { verbs => verbs })),
        ("params", render(env, "params.rbs.jinja", context! {})),
        ("introspection", render(env, "introspection.rbs.jinja", context! {})),
    ];
    if !cfg.error_types.is_empty() {
        let names: Vec<&str> = cfg.error_types.iter().map(|error| error.name.as_str()).collect();
        let module = api.crate_name.to_upper_camel_case();
        signatures.push((
            "errors",
            render(env, "errors.rbs.jinja", context! { module => module, names => names }),
        ));
    }
    signatures
        .into_iter()
        .map(|(name, content)| GeneratedFile {
            path: PathBuf::from(format!("packages/ruby/sig/{name}.rbs")),
            content,
            generated_header: true,
        })
        .collect()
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
const CONFIGURED_OWNER: &str = "    let (mut owner, registrations) = entrypoint_arguments(ruby, args)?;\n";

/// The last import in the text alef renders. The conversion helpers follow it.
const ALEF_LAST_IMPORT: &str = "use std::sync::Arc;";

/// The Rust helpers that read the server configuration. This is plain Rust, not rendered.
const CONFIG_HELPERS: &str = include_str!("../templates/magnus/service_config.rs.jinja");

/// The call that registers a native service function on the `Spikard` module, as alef renders it.
fn alef_registration(entrypoint: &str) -> String {
    format!("module.define_module_function(\"{entrypoint}\", function!(service::{entrypoint}, 1))?;")
}

/// The replacement for [`alef_registration`].
///
/// It registers the function on `Spikard::Native`, which `app.rb` makes a private constant, so
/// `Spikard::App` is the only public way to run an application. `define_module` returns the module when
/// it exists already.
fn internal_registration(entrypoint: &str) -> String {
    format!(
        "module.define_module(\"Native\")?.define_module_function(\"{entrypoint}\", \
         function!(service::{entrypoint}, -1))?;"
    )
}

/// Move the service entrypoints to the internal module `Spikard::Native`, and make them accept a
/// server configuration as an optional second argument.
fn rewrite_entrypoints(files: &mut [GeneratedFile]) -> Result<()> {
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
                 pub fn {entrypoint}(ruby: &Ruby, args: &[Value])"
            ),
            1,
        )?;
        replace_exactly(
            files,
            &library,
            &alef_registration(entrypoint),
            &internal_registration(entrypoint),
            1,
        )?;
    }
    Ok(())
}

/// Rewrite the Ruby bindings.
///
/// Compiles the service glue from [`service_api::SERVICE_FILE`] (see [`service_api::take_over`]) and
/// makes its entrypoints internal functions that apply the server configuration. Does nothing for an
/// API surface without services.
///
/// # Errors
///
/// Returns an error if the service glue cannot be rendered or `lib.rs` has an unexpected form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    service_api::take_over(api, Language::Ruby, files)?;
    rewrite_entrypoints(files)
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

    files.extend(emit_signatures(&env, api, cfg));

    Ok(files)
}

const GEMSPEC: &str = "packages/ruby/spikard.gemspec";

/// The runtime dependency line that alef scaffolds last.
const LAST_DEPENDENCY: &str = "  spec.add_dependency \"sorbet-runtime\"";

/// Rewrite the scaffolded gemspec.
///
/// `sig` ships only RBS files. RubyGems has no optional runtime dependency, so `dry-struct`, which
/// `Spikard::App` supports but never loads, is a development dependency. Does nothing when `files`
/// holds no gemspec.
///
/// # Errors
///
/// Returns an error if the scaffolded gemspec has an unknown form.
pub fn rewrite_gemspec(files: &mut [GeneratedFile]) -> Result<()> {
    let gemspec = Path::new(GEMSPEC);
    if !files.iter().any(|file| file.path == gemspec) {
        return Ok(());
    }
    replace_exactly(files, gemspec, " sig/**/* ", " sig/**/*.rbs ", 1)?;
    let dependencies = format!("  spec.add_development_dependency \"dry-struct\", \"~> 1.6\"\n{LAST_DEPENDENCY}");
    replace_exactly(files, gemspec, LAST_DEPENDENCY, &dependencies, 1)
}

/// The last line of the target block in the `Steepfile` that alef scaffolds.
const STEEP_NATIVE_IGNORE: &str = "  ignore \"lib/spikard/native.rb\"\n";

/// The library declarations that the signatures of `Spikard::App` need.
const STEEP_LIBRARIES: &str = "  library \"json\"\n";

/// Declare the libraries that `Spikard::App` uses in the scaffolded `Steepfile`.
///
/// Every file except `native.rb` is type-checked. The `Steepfile` carries no alef marker, so alef
/// never overwrites the committed copy. This rewrite covers a file that is recreated; keep the two
/// in step. Idempotent.
pub fn wire_steep_libraries(files: &mut [GeneratedFile]) {
    for file in files.iter_mut() {
        if file.path == Path::new("packages/ruby/Steepfile") && !file.content.contains(STEEP_LIBRARIES) {
            let ignore_and_libraries = format!("{STEEP_NATIVE_IGNORE}{STEEP_LIBRARIES}");
            file.content = file.content.replacen(STEEP_NATIVE_IGNORE, &ignore_and_libraries, 1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ENTRYPOINTS, NATIVE_SOURCE_DIR, STEEP_LIBRARIES, VERBS, alef_registration, emit, internal_registration,
        rewrite_entrypoints, rewrite_gemspec, transform, wire_steep_libraries,
    };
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
        rewrite_entrypoints(&mut files).unwrap();

        let library = &files[0].content;
        let service = &files[1].content;
        for entrypoint in ENTRYPOINTS {
            assert_eq!(library.matches(&internal_registration(entrypoint)).count(), 1);
            assert_eq!(library.matches(&alef_registration(entrypoint)).count(), 0);
            assert_eq!(
                service
                    .matches(&format!("pub fn {entrypoint}(ruby: &Ruby, args: &[Value]) -> "))
                    .count(),
                1
            );
        }
        assert_eq!(
            service
                .matches("let (mut owner, registrations) = entrypoint_arguments(ruby, args)?;")
                .count(),
            2
        );
        assert_eq!(service.matches("let mut owner = spikard::App::new();").count(), 0);
        assert_eq!(service.matches("Ruby::get().expect(").count(), 0);
        assert_eq!(service.matches("fn entrypoint_arguments(").count(), 1);
    }

    #[test]
    fn an_unknown_entrypoint_form_stops_generation() {
        let service = alef_service().replace("pub fn app_run(registrations: Value)", "pub fn app_run(items: Value)");
        let error = rewrite_entrypoints(&mut native_sources(service)).unwrap_err();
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
                    .matches(&format!("Native.{entrypoint}(@registrations, @config)"))
                    .count(),
                1
            );
        }
    }

    /// magnus finds the class with `Object.const_get("Spikard::RouteBuilder")`, which ignores visibility.
    #[test]
    fn the_native_functions_and_the_route_builder_are_private() {
        let app = emitted("packages/ruby/lib/spikard/app.rb");
        assert_eq!(app.matches("  private_constant :Native, :RouteBuilder\n").count(), 1);
        for qualified in ["Spikard::RouteBuilder", "Spikard.app_"] {
            assert!(!app.contains(qualified), "{qualified} is not reachable");
        }
    }

    fn emitted(path: &str) -> String {
        emit(&ApiSurface::default(), &HttpExtensionConfig::default())
            .unwrap()
            .into_iter()
            .find(|file| file.path == Path::new(path))
            .unwrap()
            .content
    }

    #[test]
    fn every_verb_has_a_signature() {
        let app = emitted("packages/ruby/lib/spikard/app.rb");
        let signatures = emitted("packages/ruby/sig/app.rbs");
        for (verb, body) in VERBS {
            let parameters = if *body { "path, body: nil, " } else { "path, " };
            assert_eq!(
                app.matches(&format!("    def {verb}({parameters}")).count(),
                1,
                "{verb}"
            );

            let parameters = if *body {
                "String path, ?body: untyped, "
            } else {
                "String path, "
            };
            assert_eq!(
                signatures.matches(&format!("    def {verb}: ({parameters}")).count(),
                1,
                "{verb}"
            );
        }
        assert!(!signatures.contains("{%"));
    }

    #[test]
    fn dry_struct_is_only_referenced_by_name() {
        for path in [
            "packages/ruby/lib/spikard/app.rb",
            "packages/ruby/lib/spikard/introspection.rb",
        ] {
            for line in emitted(path).lines().filter(|line| !line.trim_start().starts_with('#')) {
                assert!(
                    !line.replace("\"Dry::Struct\"", "").contains("Dry::"),
                    "{path}: a constant reference fails without the dry-struct gem: {line}"
                );
            }
        }
    }

    /// alef's template writes verb methods that raise `NameError`, in a stage no hook reaches.
    #[test]
    fn the_repository_owns_the_ruby_service_file() {
        let config: toml::Value = toml::from_str(include_str!("../../../../alef.toml")).unwrap();
        let owned = config["workspace"]["ownership"]["user_owned"].as_array().unwrap();
        assert!(
            owned
                .iter()
                .any(|path| path.as_str() == Some("packages/ruby/lib/spikard/service.rb"))
        );
        let service = include_str!("../../../../packages/ruby/lib/spikard/service.rb");
        assert!(service.contains("require_relative \"app\""));
        assert!(!service.contains("class App"));
    }

    fn scaffold(path: &str, content: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: Path::new(path).to_path_buf(),
            content: content.to_owned(),
            generated_header: true,
        }]
    }

    #[test]
    fn the_gem_ships_only_signatures_from_sig() {
        let stock = "Dir.glob(%W[ext/spikard_rb/**/* sig/**/* Steepfile])\n  spec.add_dependency \"sorbet-runtime\", \"~> 0.6\"\n";
        let mut files = scaffold("packages/ruby/spikard.gemspec", stock);
        rewrite_gemspec(&mut files).unwrap();
        assert_eq!(
            files[0].content,
            "Dir.glob(%W[ext/spikard_rb/**/* sig/**/*.rbs Steepfile])\n  \
             spec.add_development_dependency \"dry-struct\", \"~> 1.6\"\n  \
             spec.add_dependency \"sorbet-runtime\", \"~> 0.6\"\n"
        );
    }

    #[test]
    fn an_unknown_gemspec_is_an_error() {
        let mut files = scaffold("packages/ruby/spikard.gemspec", "Gem::Specification.new\n");
        let error = rewrite_gemspec(&mut files).unwrap_err();
        assert!(
            error
                .to_string()
                .starts_with("packages/ruby/spikard.gemspec: expected 1 occurrences")
        );
    }

    #[test]
    fn a_scaffold_without_a_gemspec_is_left_unchanged() {
        let mut files = scaffold("packages/ruby/Gemfile", "gemspec\n");
        rewrite_gemspec(&mut files).unwrap();
        assert_eq!(files[0].content, "gemspec\n");
    }

    #[test]
    fn a_recreated_steepfile_equals_the_committed_one() {
        let committed = include_str!("../../../../packages/ruby/Steepfile");
        let stock = committed.replace(STEEP_LIBRARIES, "");
        assert_ne!(stock, committed, "the committed file must declare the libraries");
        assert_eq!(
            committed.matches("  ignore ").count(),
            1,
            "only native.rb may be ignored"
        );

        let mut files = scaffold("packages/ruby/Steepfile", &stock);
        wire_steep_libraries(&mut files);
        assert_eq!(files[0].content, committed);
        wire_steep_libraries(&mut files);
        assert_eq!(files[0].content, committed);
    }
}
