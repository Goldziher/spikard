//! Ruby (magnus) emission for HTTP extension: ergonomic App layer and error classes.

use crate::config::HttpExtensionConfig;
use crate::emit::rewrite::replace_exactly;
use crate::emit::{problem, problem_codes};
use alef::core::backend::GeneratedFile;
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
        "streams.rb.jinja".to_owned(),
        include_str!("../templates/magnus/streams.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "streams.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/streams.rbs.jinja").to_owned(),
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
        "response.rb.jinja".to_owned(),
        include_str!("../templates/magnus/response.rb.jinja").to_owned(),
    )
    .expect("built-in template parse failed");
    env.add_template_owned(
        "response.rbs.jinja".to_owned(),
        include_str!("../templates/magnus/response.rbs.jinja").to_owned(),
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

    let streams_content = render(env, "streams.rb.jinja", context! {});
    files.push(GeneratedFile {
        path: PathBuf::from("packages/ruby/lib/spikard/streams.rb"),
        content: streams_content,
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

    files.push(GeneratedFile {
        path: PathBuf::from("packages/ruby/lib/spikard/response.rb"),
        content: render(env, "response.rb.jinja", context! {}),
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
        .map(|(name, body)| context! { name => *name, body => *body })
        .collect();
    let mut signatures = vec![
        ("app", render(env, "app.rbs.jinja", context! { verbs => verbs })),
        ("streams", render(env, "streams.rbs.jinja", context! {})),
        ("params", render(env, "params.rbs.jinja", context! {})),
        ("introspection", render(env, "introspection.rbs.jinja", context! {})),
        ("response", render(env, "response.rbs.jinja", context! {})),
    ];
    if !cfg.error_types.is_empty() {
        let names: Vec<String> = cfg.error_types.iter().map(|error| error.name.clone()).collect();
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
const ENTRYPOINTS: [&str; 2] = ["app_run", "app_into_router"];

/// The module declaration alef writes into `lib.rs`. alef still writes its own `service.rs`, but no
/// crate compiles it.
const ALEF_MODULE: &str = "pub mod service;";

/// The files of the module that replaces alef's service glue, beside `lib.rs`. They are plain Rust, not
/// rendered.
const GLUE: &[(&str, &str)] = &[
    (
        "service_glue/mod.rs",
        include_str!("../templates/magnus/service_glue.rs.jinja"),
    ),
    (
        "service_glue/streams.rs",
        include_str!("../templates/magnus/streams.rs.jinja"),
    ),
    (
        "service_glue/work_queue.rs",
        include_str!("../templates/magnus/work_queue.rs.jinja"),
    ),
];

/// The call that registers a native service function on the `Spikard` module, as alef renders it.
fn alef_registration(entrypoint: &str) -> String {
    format!("module.define_module_function(\"{entrypoint}\", function!(service::{entrypoint}, 1))?;")
}

/// Compile the service glue of this extension instead of alef's.
///
/// alef's glue calls a handler on the thread that runs the server, so one slow handler stops every
/// connection. This one gives each call to a Ruby thread. It defines its functions on
/// `Spikard::Native`, which `app.rb` makes a private constant, so `Spikard::App` is the only public way
/// to run an application.
///
/// Does nothing for an API surface without services.
///
/// # Errors
///
/// Returns an error if `lib.rs` has an unexpected form.
pub fn transform(api: &ApiSurface, files: &mut Vec<GeneratedFile>) -> Result<()> {
    if api.services.is_empty() {
        return Ok(());
    }
    let source = Path::new(NATIVE_SOURCE_DIR);
    let library = source.join("lib.rs");
    replace_exactly(files, &library, ALEF_MODULE, "pub mod service_glue;", 1)?;
    let [run, into_router] = ENTRYPOINTS;
    replace_exactly(
        files,
        &library,
        &alef_registration(run),
        "service_glue::define(ruby, module)?;",
        1,
    )?;
    replace_exactly(files, &library, &alef_registration(into_router), "", 1)?;
    files.extend(GLUE.iter().map(|(name, content)| GeneratedFile {
        path: source.join(name),
        content: (*content).to_owned(),
        generated_header: true,
    }));
    Ok(())
}

/// The conversion from the core type that needs [`JWT_KEY_DEFAULT`].
const JWT_KEY_CONVERSION: &str = "impl From<JwtKeySource> for spikard::JwtKeySource {";

/// The `Default` that alef writes for the Elixir binding and not for this one.
///
/// Its conversion from the non-exhaustive core enum ends in `_ => Default::default()`. An empty secret
/// is refused when the server starts.
const JWT_KEY_DEFAULT: &str = "impl Default for JwtKeySource {
    fn default() -> Self {
        Self::Secret {
            secret: String::new(),
        }
    }
}

";

/// Give the `JwtKeySource` of the Ruby binding a default.
///
/// # Errors
///
/// Returns an error if `lib.rs` no longer has the conversion.
pub fn default_jwt_key_source(files: &mut [GeneratedFile]) -> Result<()> {
    let library = Path::new(NATIVE_SOURCE_DIR).join("lib.rs");
    let with_default = format!("{JWT_KEY_DEFAULT}{JWT_KEY_CONVERSION}");
    replace_exactly(files, &library, JWT_KEY_CONVERSION, &with_default, 1)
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
    files.extend(problem_codes::ruby()?);
    files.extend(problem::ruby()?);

    Ok(files)
}

const GEMSPEC: &str = "packages/ruby/spikard.gemspec";

/// The runtime dependency line that alef scaffolds last.
const LAST_DEPENDENCY: &str = "  spec.add_dependency \"sorbet-runtime\"";

/// Rewrite the scaffolded gemspec.
///
/// `sig` ships only RBS files. `RubyGems` has no optional runtime dependency, so `dry-struct`, which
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

/// The queue of the generated crate, which cannot run tests of its own: it links only into Ruby.
#[cfg(test)]
#[path = "../templates/magnus/work_queue.rs.jinja"]
mod work_queue;

#[cfg(test)]
mod tests {
    use super::work_queue::{Popped, WorkQueue};
    use super::{
        ENTRYPOINTS, GLUE, NATIVE_SOURCE_DIR, STEEP_LIBRARIES, VERBS, emit, rewrite_gemspec, transform,
        wire_steep_libraries,
    };
    use crate::config::HttpExtensionConfig;
    use alef::core::backend::GeneratedFile;
    use alef::core::ir::{ApiSurface, ServiceDef};
    use std::future::Future;
    use std::num::NonZeroUsize;
    use std::path::Path;
    use std::pin::pin;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;
    use std::task::{Context, Poll, Waker};
    use std::thread;
    use std::time::Duration;

    const LIBRARY: &str = r#"pub mod service;
fn ruby_init(ruby: &Ruby) -> Result<(), Error> {
    // Service entrypoints
    module.define_module_function("app_run", function!(service::app_run, 1))?;
    module.define_module_function("app_into_router", function!(service::app_into_router, 1))?;
"#;

    fn library(content: &str) -> Vec<GeneratedFile> {
        vec![GeneratedFile {
            path: Path::new(NATIVE_SOURCE_DIR).join("lib.rs"),
            content: content.to_owned(),
            generated_header: true,
        }]
    }

    fn surface_with_app() -> ApiSurface {
        ApiSurface {
            services: vec![ServiceDef {
                name: "App".to_owned(),
                rust_path: "spikard::App".to_owned(),
                constructor: alef::core::ir::MethodDef::default(),
                configurators: Vec::new(),
                registrations: Vec::new(),
                entrypoints: Vec::new(),
                doc: String::new(),
                cfg: None,
            }],
            ..ApiSurface::default()
        }
    }

    #[test]
    fn the_library_compiles_the_glue_of_the_extension() {
        let mut files = library(LIBRARY);
        transform(&surface_with_app(), &mut files).unwrap();

        let content = &files[0].content;
        assert!(content.starts_with("pub mod service_glue;\n"));
        assert_eq!(content.matches("service_glue::define(ruby, module)?;").count(), 1);
        assert!(!content.contains("service::"), "{content}");
        assert!(!content.contains("define_module_function"), "{content}");
        let paths: Vec<_> = files[1..].iter().map(|file| file.path.as_path()).collect();
        let source = Path::new(NATIVE_SOURCE_DIR);
        assert_eq!(
            paths,
            [
                source.join("service_glue/mod.rs"),
                source.join("service_glue/streams.rs"),
                source.join("service_glue/work_queue.rs")
            ]
        );
    }

    #[test]
    fn an_unknown_library_form_stops_generation() {
        let unknown = LIBRARY.replace("service::app_run, 1", "service::app_run, 2");
        let error = transform(&surface_with_app(), &mut library(&unknown)).unwrap_err();
        assert!(error.to_string().contains("found 0"), "{error}");
    }

    #[test]
    fn a_surface_without_services_changes_nothing() {
        let mut files = library(LIBRARY);
        transform(&ApiSurface::default(), &mut files).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].content, LIBRARY);
    }

    /// `rb_thread_call_with_gvl` is how a server thread would enter Ruby.
    #[test]
    fn no_server_thread_enters_ruby() {
        let glue: String = GLUE.iter().map(|(_, content)| *content).collect();
        assert!(glue.contains("rb_thread_call_without_gvl2("));
        for forbidden in [
            "with_gvl(",
            "eval",
            "Opaque",
            "new_current_thread",
            ".unwrap()",
            ".expect(",
        ] {
            assert!(!glue.contains(forbidden), "{forbidden}");
        }
    }

    fn queue<T>(capacity: usize) -> WorkQueue<T> {
        WorkQueue::new(NonZeroUsize::new(capacity).unwrap())
    }

    /// Poll `future` once and drop it.
    fn poll_once<F: Future>(future: F) -> Poll<F::Output> {
        pin!(future).poll(&mut Context::from_waker(Waker::noop()))
    }

    fn pop<T>(queue: &WorkQueue<T>) -> Popped<T> {
        queue.pop(&AtomicBool::new(false), |_| true)
    }

    #[test]
    fn items_leave_the_queue_in_order() {
        let queue = queue(2);
        for item in [1, 2] {
            assert_eq!(poll_once(queue.push(item)), Poll::Ready(Ok(())));
        }
        assert_eq!([pop(&queue), pop(&queue)], [Popped::Item(1), Popped::Item(2)]);
    }

    #[test]
    fn a_push_waits_while_the_queue_is_full() {
        let queue = queue(1);
        assert_eq!(poll_once(queue.push(1)), Poll::Ready(Ok(())));
        assert_eq!(poll_once(queue.push(2)), Poll::Pending);

        assert_eq!(pop(&queue), Popped::Item(1));
        assert_eq!(poll_once(queue.push(3)), Poll::Ready(Ok(())));
        assert_eq!(
            pop(&queue),
            Popped::Item(3),
            "the dropped push of 2 left nothing behind"
        );
    }

    #[test]
    fn a_pop_drops_the_items_that_nobody_waits_for() {
        let queue = queue(2);
        for item in [1, 2] {
            assert_eq!(poll_once(queue.push(item)), Poll::Ready(Ok(())));
        }
        assert_eq!(queue.pop(&AtomicBool::new(false), |item| *item == 2), Popped::Item(2));
        for item in [3, 4] {
            assert_eq!(poll_once(queue.push(item)), Poll::Ready(Ok(())), "both places are free");
        }
    }

    #[test]
    fn a_closed_queue_gives_new_items_back_and_the_old_ones_out() {
        let queue = queue(2);
        assert_eq!(poll_once(queue.push(1)), Poll::Ready(Ok(())));
        assert!(!queue.is_closed());
        queue.close();
        assert!(queue.is_closed());
        assert_eq!(poll_once(queue.push(2)), Poll::Ready(Err(2)));
        assert_eq!([pop(&queue), pop(&queue)], [Popped::Item(1), Popped::Closed]);
    }

    #[test]
    fn closing_wakes_every_waiter() {
        let queue = Arc::new(queue::<u8>(1));
        let waiters = [(); 2].map(|()| {
            let queue = Arc::clone(&queue);
            thread::spawn(move || pop(&queue))
        });
        thread::sleep(Duration::from_millis(50));
        queue.close();
        for waiter in waiters {
            assert_eq!(waiter.join().unwrap(), Popped::Closed);
        }
    }

    #[test]
    fn an_interrupt_wakes_only_its_own_waiter() {
        let queue = Arc::new(queue(1));
        let interrupted = Arc::new(AtomicBool::new(false));
        let first = {
            let (queue, interrupted) = (Arc::clone(&queue), Arc::clone(&interrupted));
            thread::spawn(move || queue.pop(&interrupted, |_| true))
        };
        let second = {
            let queue = Arc::clone(&queue);
            thread::spawn(move || pop(&queue))
        };
        thread::sleep(Duration::from_millis(50));
        queue.interrupt(&interrupted);
        assert_eq!(first.join().unwrap(), Popped::Interrupted);
        assert!(!second.is_finished());

        assert_eq!(poll_once(queue.push(1)), Poll::Ready(Ok(())));
        assert_eq!(second.join().unwrap(), Popped::Item(1));
    }

    #[test]
    fn the_ergonomic_app_passes_its_configuration_to_every_entrypoint() {
        let files = emit(&ApiSurface::default(), &HttpExtensionConfig::default()).unwrap();
        let app = files
            .iter()
            .find(|file| file.path == Path::new("packages/ruby/lib/spikard/app.rb"))
            .unwrap();
        for call in [
            "Native.app_run(@registrations.map(&:first), @config, calls, native_stream_routes, connections)",
            "Native.app_into_router(@registrations.map(&:first), @config, native_stream_routes)",
        ] {
            assert_eq!(app.content.matches(call).count(), 1, "{call}");
        }
        let glue = GLUE[0].1;
        for entrypoint in ENTRYPOINTS {
            assert_eq!(
                glue.matches(&format!("native.define_module_function(\"{entrypoint}\", "))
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
        // RuboCop writes the parentheses that the scaffold of alef leaves out.
        let committed = include_str!("../../../../packages/ruby/Steepfile")
            .replace("target(:lib)", "target :lib")
            .replace("(\"", " \"")
            .replace("\")", "\"");
        let committed = committed.as_str();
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
