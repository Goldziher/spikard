//! Generated source contains the declarations of the spec and nothing else, whatever its strings say.
//!
//! Every document in `testing_data/openapi_schemas` is rendered in every language through the
//! templates in `tests/corpus`, which write names, wire names, defaults, examples and descriptions in
//! every context a helper exists for. The language's own parser then reports what the file declares
//! and what its string literals evaluate to. The `corpus_*` documents hold the unusual strings.
//!
//! The back ends of the generators write more than those templates do. Each corpus document and its
//! twin with plain words, from `tests/corpus/twin.rs`, are generated, and the parser has to find the
//! same declarations in both. `spikard-cli` does this for the PHP and Elixir generators.
//!
//! The parsers need `python3`, `node`, `ruby`, `php` and `elixir` on the `PATH`, and a TypeScript
//! older than 7, from `node_modules` or `SPIKARD_TYPESCRIPT`. A missing one is a failure.

#[path = "corpus/twin.rs"]
mod twin;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use minijinja::{Environment, ErrorKind, Value};
use serde::Serialize;
use spikard_codegen::backend::Backend;
use spikard_codegen::escape::{Escaped, IdentifierKind, Language, Scope};
use spikard_codegen::frontend::openapi;
use spikard_codegen::ir::{Api, OperationBinding, Shape, TypeDef};
use spikard_codegen::render;

const CORPUS: [&str; 3] = [
    "corpus_punctuation.json",
    "corpus_reserved_words.json",
    "corpus_text.json",
];

/// What the templates render.
#[derive(Serialize)]
struct View {
    comments: Vec<String>,
    types: Vec<TypeView>,
    operations: Vec<OperationView>,
}

#[derive(Serialize)]
struct TypeView {
    name: Escaped,
    is_enum: bool,
    docs: String,
    members: Vec<MemberView>,
}

/// A field or an enum value.
#[derive(Serialize)]
struct MemberView {
    name: Escaped,
    wire: String,
    docs: String,
    default: Option<String>,
    examples: Vec<String>,
}

#[derive(Serialize)]
struct OperationView {
    name: Escaped,
    path: String,
    docs: String,
    parameters: Vec<ParameterView>,
}

#[derive(Serialize)]
struct ParameterView {
    name: Escaped,
    wire: String,
}

/// The value of a string, and the JSON of anything else.
fn as_text(value: &serde_json::Value) -> String {
    value.as_str().map_or_else(|| value.to_string(), str::to_owned)
}

impl View {
    fn new(api: &Api, language: Language) -> Self {
        let mut types = Scope::new(language);
        types.reserve("Operations");
        let mut functions = Scope::new(language);
        let mut comments = vec![api.info.title.clone()];
        comments.extend(api.info.docs.description.clone());
        comments.extend(api.tags.iter().map(|tag| tag.name.clone()));
        Self {
            comments,
            types: api
                .types
                .values()
                .map(|definition| TypeView {
                    name: types.claim(&definition.name, IdentifierKind::Type),
                    is_enum: matches!(definition.shape, Shape::Enum { .. }),
                    docs: definition.facets.docs.description.clone().unwrap_or_default(),
                    members: members(definition, language),
                })
                .collect(),
            operations: api
                .operations
                .iter()
                .map(|operation| {
                    let mut parameters = Scope::new(language);
                    OperationView {
                        name: functions.claim(&operation.id, IdentifierKind::Function),
                        path: match &operation.binding {
                            OperationBinding::Http { path, .. } => path.clone(),
                            OperationBinding::JsonRpc { method, .. } => method.clone(),
                        },
                        docs: operation.docs.description.clone().unwrap_or_default(),
                        parameters: operation
                            .parameters
                            .iter()
                            .map(|parameter| ParameterView {
                                name: parameters.claim(&parameter.name, IdentifierKind::Variable),
                                wire: parameter.name.clone(),
                            })
                            .collect(),
                    }
                })
                .collect(),
        }
    }

    /// What the parser of the language should find in the rendered source.
    fn expected(&self) -> Report {
        let mut report = Report::default();
        for definition in &self.types {
            report.declarations.push(format!("type {}", definition.name));
            for member in &definition.members {
                report
                    .declarations
                    .push(format!("member {}.{}", definition.name, member.name));
                report.strings.push(member.wire.clone());
                report.strings.extend(member.default.clone());
            }
        }
        for operation in &self.operations {
            let parameters: Vec<&str> = operation
                .parameters
                .iter()
                .map(|parameter| parameter.name.as_str())
                .collect();
            report
                .declarations
                .push(format!("function {}({})", operation.name, parameters.join(", ")));
            report
                .strings
                .extend(operation.parameters.iter().map(|parameter| parameter.wire.clone()));
            report.strings.push(operation.path.clone());
        }
        report
    }
}

fn members(definition: &TypeDef, language: Language) -> Vec<MemberView> {
    let mut names = Scope::new(language);
    match &definition.shape {
        Shape::Struct { fields, .. } => fields
            .iter()
            .map(|field| MemberView {
                name: names.claim(&field.name, IdentifierKind::Variable),
                wire: field.name.clone(),
                docs: field.schema.facets.docs.description.clone().unwrap_or_default(),
                default: field.schema.facets.default.as_ref().map(as_text),
                examples: field.schema.facets.docs.examples.iter().map(as_text).collect(),
            })
            .collect(),
        Shape::Enum { values, .. } => values
            .iter()
            .map(|value| MemberView {
                name: names.claim(&as_text(value), IdentifierKind::Variant),
                wire: as_text(value),
                docs: String::new(),
                default: None,
                examples: Vec::new(),
            })
            .collect(),
        Shape::Union { .. } | Shape::Alias { .. } => Vec::new(),
    }
}

/// What one source file declares, in source order.
#[derive(Debug, Default, PartialEq, Eq)]
struct Report {
    /// `type T`, `member T.m` or `function f(a, b)`, and `unexpected …` for any other syntax.
    declarations: Vec<String>,
    /// The values of the string literals.
    strings: Vec<String>,
}

impl Report {
    /// Read the output of one of the scripts in `tests/corpus`.
    fn from_json(value: &serde_json::Value) -> Self {
        let list = |key: &str| {
            let items = value[key].as_array().expect("a list");
            items
                .iter()
                .map(|item| item.as_str().expect("a string").to_owned())
                .collect()
        };
        Self {
            declarations: list("declarations"),
            strings: list("strings"),
        }
    }

    /// The first difference to `expected`, if there is one.
    fn difference(&self, expected: &Self) -> Option<String> {
        [
            (&self.declarations, &expected.declarations),
            (&self.strings, &expected.strings),
        ]
        .into_iter()
        .find_map(|(found, expected)| {
            let index = (0..found.len().max(expected.len())).find(|&index| found.get(index) != expected.get(index))?;
            Some(format!(
                "expected {:?}, found {:?}",
                expected.get(index),
                found.get(index)
            ))
        })
    }
}

fn spec_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas")
}

fn corpus_file(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/corpus").join(name)
}

fn read(path: &Path) -> String {
    fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// The representation of every document, by file name.
fn specs() -> Vec<(String, Api)> {
    let names: BTreeSet<String> = fs::read_dir(spec_dir())
        .expect("the spec directory")
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8 name")
        })
        .collect();
    for name in CORPUS {
        assert!(names.contains(name), "{name} is missing from {names:?}");
    }
    names
        .into_iter()
        .map(|name| {
            let parsed =
                openapi::parse(&read(&spec_dir().join(&name))).unwrap_or_else(|error| panic!("{name}: {error}"));
            (name, parsed.api)
        })
        .collect()
}

fn template(language: Language) -> String {
    read(&corpus_file(&format!("{}.jinja", language.as_str())))
}

fn render_view(environment: &Environment<'_>, template: &str, view: &View) -> Result<String, minijinja::Error> {
    environment.render_str(template, Value::from(minijinja::value::Serde(view)))
}

/// The sources of all documents, rendered in `language` and parsed again.
fn check(language: Language) {
    let environment = render::environment(language);
    let template = template(language);
    let mut expected = Vec::new();
    let mut sources = Vec::new();
    let mut names = Vec::new();
    for (name, api) in specs() {
        let view = View::new(&api, language);
        sources.push(render_view(&environment, &template, &view).unwrap_or_else(|error| panic!("{name}: {error:#}")));
        expected.push(view.expected());
        names.push(name);
    }

    let reports = parse(language, "corpus", &sources).unwrap_or_else(|error| panic!("{language:?}: {error}"));
    assert_eq!(reports.len(), expected.len());
    let differences: Vec<String> = reports
        .iter()
        .zip(&expected)
        .zip(&names)
        .filter_map(|((found, expected), name)| {
            found
                .difference(expected)
                .map(|difference| format!("{name}: {difference}"))
        })
        .collect();
    assert!(differences.is_empty(), "{language:?}:\n{}", differences.join("\n"));

    // The comparison must notice source that escaped from its context.
    let mut tampered = sources[0].clone();
    tampered.push_str(match language {
        Language::Rust => "\npub struct Injected;\n",
        Language::Python => "\nclass Injected: pass\n",
        Language::TypeScript | Language::Php => "\nclass Injected {}\n",
        Language::Ruby => "\nclass Injected; end\n",
        Language::Elixir => "\ndefmodule Injected do\nend\n",
    });
    let reports = parse(language, "tampered", &[tampered]).unwrap_or_else(|error| panic!("{language:?}: {error}"));
    assert!(
        reports[0]
            .difference(&expected[0])
            .is_some_and(|difference| difference.contains("type Injected")),
        "{language:?} accepted an injected declaration"
    );
}

/// Parse `sources` with the language's own parser.
fn parse(language: Language, directory: &str, sources: &[String]) -> Result<Vec<Report>, String> {
    let (program, script, extension) = match language {
        Language::Rust => {
            return sources
                .iter()
                .map(|source| rust::report(source).map_err(|error| error.to_string()))
                .collect();
        }
        Language::Python => ("python3", "parse.py", "py"),
        Language::TypeScript => ("node", "parse.mjs", "ts"),
        Language::Ruby => ("ruby", "parse.rb", "rb"),
        Language::Php => ("php", "parse.php", "php"),
        Language::Elixir => ("elixir", "parse.exs", "ex"),
    };
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("escape")
        .join(language.as_str())
        .join(directory);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;

    let mut command = Command::new(program);
    command.arg(corpus_file(script));
    if language == Language::TypeScript {
        command.env("SPIKARD_TYPESCRIPT", typescript_compiler());
    }
    for (index, source) in sources.iter().enumerate() {
        let path = directory.join(format!("source{index}.{extension}"));
        fs::write(&path, source).map_err(|error| error.to_string())?;
        command.arg(path);
    }
    let output = command
        .output()
        .map_err(|error| format!("{program} is needed to check the generated source: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    let reports: Vec<serde_json::Value> = serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())?;
    Ok(reports.iter().map(Report::from_json).collect())
}

/// The library of a TypeScript that has a parser API. The repository type-checks with TypeScript 7,
/// which has none, but a development tool of `spikard-node` depends on an earlier version.
fn typescript_compiler() -> PathBuf {
    if let Some(path) = std::env::var_os("SPIKARD_TYPESCRIPT") {
        return path.into();
    }
    let store = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../node_modules/.pnpm");
    let mut candidates: Vec<PathBuf> = fs::read_dir(&store)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("typescript@"))
        .map(|entry| entry.path().join("node_modules/typescript/lib/typescript.js"))
        .filter(|path| path.exists())
        .collect();
    candidates.sort();
    candidates.pop().unwrap_or_else(|| {
        panic!(
            "no TypeScript with a parser API in {}: run `pnpm install`, or set SPIKARD_TYPESCRIPT to the \
             lib/typescript.js of TypeScript 6 or older",
            store.display()
        )
    })
}

/// The back ends render the same documents through their own templates. This checks that the
/// language accepts the result of every document. `back_ends_declare_only_what_the_spec_does`
/// compares the declarations for the corpus, and `openapi_backends` the text for the other documents.
#[test]
fn back_ends_write_valid_source() {
    for backend in Backend::ALL {
        let mut sources = Vec::new();
        for entry in fs::read_dir(spec_dir()).expect("the spec directory") {
            let path = entry.expect("directory entry").path();
            let parsed = openapi::parse(&read(&path)).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
            sources.push(backend.generate(parsed.clone()).expect("generated code").code);
            let project = backend.project(parsed).expect("a generated project");
            sources.extend(project.files.into_iter().map(|file| file.code));
        }
        assert!(sources.len() >= CORPUS.len());
        check_syntax(backend, "backends", &sources).unwrap_or_else(|error| panic!("{backend:?}: {error}"));
        let broken = ["(".to_owned()];
        assert!(
            check_syntax(backend, "broken", &broken).is_err(),
            "{backend:?} accepted a syntax error"
        );
    }
}

/// The single file and every file of the project.
fn backend_sources(backend: Backend, document: &serde_json::Value) -> Vec<String> {
    let parsed = openapi::parse(&document.to_string()).expect("a valid document");
    let single = backend.generate(parsed.clone()).expect("generated code");
    let project = backend.project(parsed).expect("a generated project");
    std::iter::once(single.code)
        .chain(project.files.into_iter().map(|file| file.code))
        .collect()
}

/// The kinds of the declarations of each source, without their names, as the parser finds them.
fn skeletons(backend: Backend, directory: &str, sources: &[String]) -> Result<Vec<Vec<String>>, String> {
    let (program, script, extension) = match backend {
        Backend::Rust => {
            return sources
                .iter()
                .map(|source| {
                    let file = syn::parse_file(source).map_err(|error| error.to_string())?;
                    let mut found = Vec::new();
                    rust::skeleton(&file.items, &mut found);
                    found.sort();
                    Ok(found)
                })
                .collect();
        }
        Backend::Python(_) => ("python3", "skeleton.py", "py"),
        Backend::TypeScript => ("node", "skeleton.mjs", "ts"),
        Backend::Ruby => ("ruby", "skeleton.rb", "rb"),
    };
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("skeleton")
        .join(format!("{backend:?}").replace(['(', ')'], "_"))
        .join(directory);
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let mut command = Command::new(program);
    command.arg(corpus_file(script));
    if backend == Backend::TypeScript {
        command.env("SPIKARD_TYPESCRIPT", typescript_compiler());
    }
    for (index, source) in sources.iter().enumerate() {
        let path = directory.join(format!("source{index}.{extension}"));
        fs::write(&path, source).map_err(|error| error.to_string())?;
        command.arg(path);
    }
    let output = command
        .output()
        .map_err(|error| format!("{program} is needed to check the generated source: {error}"))?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).into_owned());
    }
    serde_json::from_slice(&output.stdout).map_err(|error| error.to_string())
}

#[test]
fn back_ends_declare_only_what_the_spec_does() {
    for backend in Backend::ALL {
        for name in CORPUS {
            let corpus: serde_json::Value =
                serde_json::from_str(&read(&spec_dir().join(name))).expect("a JSON document");
            let sources = backend_sources(backend, &corpus);
            let parse = |directory: &str, sources: &[String]| {
                skeletons(backend, &format!("{name}/{directory}"), sources)
                    .unwrap_or_else(|error| panic!("{backend:?} {name}: {error}"))
            };
            let found = parse("corpus", &sources);
            let expected = parse("twin", &backend_sources(backend, &twin::twin(&corpus)));
            assert_eq!(found.len(), expected.len(), "{backend:?} {name}");
            for (index, (found, expected)) in found.iter().zip(&expected).enumerate() {
                assert_eq!(found, expected, "{backend:?} {name}: source {index}");
            }

            // The comparison must notice source that escaped from its context.
            let injected = match backend {
                Backend::Rust => "\npub struct Injected;\n",
                Backend::Python(_) => "\nclass Injected: pass\n",
                Backend::TypeScript => "\nclass Injected {}\n",
                Backend::Ruby => "\nclass Injected; end\n",
            };
            let tampered = parse("tampered", &[format!("{}{injected}", sources[0])]);
            assert_ne!(
                tampered[0], expected[0],
                "{backend:?} {name} accepted an injected declaration"
            );
        }
    }
}

fn check_syntax(backend: Backend, directory: &str, sources: &[String]) -> Result<(), String> {
    const PYTHON: &str = "import ast, sys\nfor path in sys.argv[1:]: ast.parse(open(path, encoding='utf-8').read())";
    const RUBY: &str = "ARGV.each { |path| RubyVM::InstructionSequence.compile_file(path) }";
    const TYPESCRIPT: &str = "const ts = require(process.env.SPIKARD_TYPESCRIPT);
        const { readFileSync } = require('node:fs');
        for (const path of process.argv.slice(1)) {
            const result = ts.transpileModule(readFileSync(path, 'utf8'), { reportDiagnostics: true });
            if (result.diagnostics.length > 0) throw new Error(ts.formatDiagnostics(result.diagnostics, {
                getCanonicalFileName: (name) => name, getCurrentDirectory: () => '', getNewLine: () => '\\n' }));
        }";
    let (program, script) = match backend {
        Backend::Rust => {
            return sources
                .iter()
                .try_for_each(|source| syn::parse_file(source).map(|_| ()).map_err(|error| error.to_string()));
        }
        Backend::Python(_) => ("python3", ["-c", PYTHON]),
        Backend::TypeScript => ("node", ["-e", TYPESCRIPT]),
        Backend::Ruby => ("ruby", ["-e", RUBY]),
    };
    let directory = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(directory)
        .join(format!("{backend:?}").replace(['(', ')'], "_"));
    fs::create_dir_all(&directory).map_err(|error| error.to_string())?;
    let mut command = Command::new(program);
    command.args(script);
    if backend == Backend::TypeScript {
        command.env("SPIKARD_TYPESCRIPT", typescript_compiler());
    }
    for (index, source) in sources.iter().enumerate() {
        let path = directory.join(format!("source{index}"));
        fs::write(&path, source).map_err(|error| error.to_string())?;
        command.arg(path);
    }
    let output = command
        .output()
        .map_err(|error| format!("{program} is needed to check the generated source: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).into_owned())
    }
}

mod rust {
    use syn::punctuated::Punctuated;
    use syn::visit::Visit;
    use syn::{Attribute, Block, Expr, Field, FnArg, Item, ItemFn, Lit, Meta, Pat, Stmt, Token};

    use super::Report;

    pub fn report(source: &str) -> syn::Result<Report> {
        let mut report = Report::default();
        for item in syn::parse_file(source)?.items {
            match item {
                Item::Struct(item) => {
                    report.declarations.push(format!("type {}", item.ident));
                    report.attributes(&item.attrs)?;
                    for field in &item.fields {
                        report.field(&item.ident.to_string(), field)?;
                    }
                }
                Item::Enum(item) => {
                    report.declarations.push(format!("type {}", item.ident));
                    report.attributes(&item.attrs)?;
                    for variant in &item.variants {
                        report
                            .declarations
                            .push(format!("member {}.{}", item.ident, variant.ident));
                        report.attributes(&variant.attrs)?;
                    }
                }
                Item::Fn(item) => report.function(&item)?,
                _ => report.unexpected("item"),
            }
        }
        Ok(report)
    }

    /// The kind of every item and the number of its members, with the statements and items inside bodies.
    pub fn skeleton(items: &[Item], found: &mut Vec<String>) {
        let mut visitor = Skeleton(found);
        for item in items {
            visitor.visit_item(item);
        }
    }

    struct Skeleton<'a>(&'a mut Vec<String>);

    impl<'ast> Visit<'ast> for Skeleton<'_> {
        fn visit_item(&mut self, item: &'ast Item) {
            let entry = match item {
                Item::Struct(item) => format!("struct of {}", item.fields.len()),
                Item::Enum(item) => format!("enum of {}", item.variants.len()),
                Item::Impl(item) => format!("impl of {}", item.items.len()),
                Item::Trait(item) => format!("trait of {}", item.items.len()),
                Item::Mod(_) => "mod".to_owned(),
                Item::Fn(_) => "fn".to_owned(),
                Item::Use(_) => "use".to_owned(),
                Item::Const(_) => "const".to_owned(),
                Item::Static(_) => "static".to_owned(),
                Item::Type(_) => "type".to_owned(),
                Item::Macro(_) => "macro".to_owned(),
                _ => "other item".to_owned(),
            };
            self.0.push(entry);
            syn::visit::visit_item(self, item);
        }

        fn visit_stmt(&mut self, statement: &'ast Stmt) {
            self.0.push("statement".to_owned());
            syn::visit::visit_stmt(self, statement);
        }
    }

    impl Report {
        fn unexpected(&mut self, what: &str) {
            self.declarations.push(format!("unexpected {what}"));
        }

        /// Skip documentation, and record the strings in `#[member(name = "…", default = "…")]`.
        fn attributes(&mut self, attributes: &[Attribute]) -> syn::Result<()> {
            for attribute in attributes {
                if attribute.path().is_ident("doc") {
                    continue;
                }
                if !attribute.path().is_ident("member") {
                    self.unexpected("attribute");
                    continue;
                }
                for argument in attribute.parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)? {
                    match argument {
                        Meta::NameValue(argument) => self.string(&argument.value),
                        _ => self.unexpected("attribute argument"),
                    }
                }
            }
            Ok(())
        }

        fn field(&mut self, owner: &str, field: &Field) -> syn::Result<()> {
            match &field.ident {
                Some(name) => self.declarations.push(format!("member {owner}.{name}")),
                None => self.unexpected("field"),
            }
            self.attributes(&field.attrs)
        }

        fn function(&mut self, item: &ItemFn) -> syn::Result<()> {
            let mut parameters = Vec::new();
            for input in &item.sig.inputs {
                match input {
                    FnArg::Typed(input) => match &*input.pat {
                        Pat::Ident(name) => parameters.push(name.ident.to_string()),
                        _ => self.unexpected("pattern"),
                    },
                    FnArg::Receiver(_) => self.unexpected("receiver"),
                }
            }
            self.declarations
                .push(format!("function {}({})", item.sig.ident, parameters.join(", ")));
            self.attributes(&item.attrs)?;
            self.body(&item.block);
            Ok(())
        }

        fn body(&mut self, block: &Block) {
            for statement in &block.stmts {
                if let Stmt::Expr(Expr::Array(array), None) = statement {
                    for element in &array.elems {
                        self.string(element);
                    }
                } else {
                    self.unexpected("statement");
                }
            }
        }

        fn string(&mut self, expression: &Expr) {
            match expression {
                Expr::Lit(literal) => match &literal.lit {
                    Lit::Str(text) => self.strings.push(text.value()),
                    _ => self.unexpected("literal"),
                },
                _ => self.unexpected("expression"),
            }
        }
    }
}

#[test]
fn rust_source_declares_only_what_the_spec_does() {
    check(Language::Rust);
}

#[test]
fn python_source_declares_only_what_the_spec_does() {
    check(Language::Python);
}

#[test]
fn typescript_source_declares_only_what_the_spec_does() {
    check(Language::TypeScript);
}

#[test]
fn ruby_source_declares_only_what_the_spec_does() {
    check(Language::Ruby);
}

#[test]
fn php_source_declares_only_what_the_spec_does() {
    check(Language::Php);
}

#[test]
fn elixir_source_declares_only_what_the_spec_does() {
    check(Language::Elixir);
}

/// Every version of `template` in which one string filter is missing.
fn without_one_filter(template: &str) -> Vec<String> {
    template
        .match_indices("{{")
        .filter_map(|(start, _)| {
            let length = template[start..].find("}}")?;
            let filter = start + template[start..start + length].find(" | ")?;
            let end = start + length;
            Some(format!("{}{}", &template[..filter], &template[end..]))
        })
        .collect()
}

#[test]
fn a_template_that_writes_a_string_without_a_helper_fails() {
    let api = specs()
        .into_iter()
        .find_map(|(name, api)| (name == CORPUS[0]).then_some(api))
        .expect("the corpus");
    for language in Language::ALL {
        let environment = render::environment(language);
        let view = View::new(&api, language);
        let templates = without_one_filter(&template(language));
        assert!(templates.len() >= 8, "{language:?}: {} filters", templates.len());
        for template in templates {
            let error = render_view(&environment, &template, &view).expect_err("a string without a helper");
            assert_eq!(error.kind(), ErrorKind::BadEscape, "{language:?}: {error:#}");
        }
    }
}

/// The guard against unescaped strings is part of the environment, so nothing may create another one.
#[test]
fn only_the_render_module_creates_a_template_environment() {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut directories = vec![source.clone()];
    let mut found = Vec::new();
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory).expect("a source directory") {
            let path = entry.expect("directory entry").path();
            if path.is_dir() {
                directories.push(path);
            } else {
                let text = read(&path);
                if [
                    "Environment::new",
                    "Environment::empty",
                    "Environment::default",
                    "from_safe_string",
                ]
                .iter()
                .any(|constructor| text.contains(constructor))
                {
                    found.push(path.strip_prefix(&source).expect("a path in src").to_owned());
                }
            }
        }
    }
    found.sort();
    assert_eq!(found, [Path::new("escape/mod.rs"), Path::new("render.rs")]);
}
