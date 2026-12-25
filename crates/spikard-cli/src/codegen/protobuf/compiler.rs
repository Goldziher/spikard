//! Compiles `.proto` files with `protox` and reads the descriptors with `prost-reflect`.
//!
//! `protox` does what `protoc` does: it resolves every import and type name and rejects what the
//! language does not allow. The descriptors therefore hold no unresolved reference.

use super::schema::{
    EnumDef, EnumValue, FieldDef, FieldLabel, MessageDef, MethodDef, ProtoType, ProtobufSchema, ServiceDef,
};
use crate::workspace::{Workspace, WorkspaceError};
use heck::ToUpperCamelCase;
use prost_reflect::{
    DescriptorPool, EnumDescriptor, FieldDescriptor, FileDescriptor, Kind, MessageDescriptor, ServiceDescriptor, Syntax,
};
use protox::Compiler;
use protox::file::{File, FileResolver, GoogleFileResolver};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use thiserror::Error;

/// Name of a schema that has no path.
const UNNAMED_FILE: &str = "schema.proto";
/// Directory and package of the types that come with Protobuf.
const WELL_KNOWN_DIRECTORY: &str = "google/protobuf/";
const WELL_KNOWN_PACKAGE: &str = "google.protobuf";

/// Why a Protobuf schema was not compiled.
#[derive(Debug, Error)]
pub enum ProtobufError {
    /// The schema file cannot be read
    #[error("Failed to read proto file: {path}")]
    Read {
        /// The schema file
        path: PathBuf,
        /// Reason given by the operating system
        source: io::Error,
    },

    /// A file is not valid Protobuf, or an import does not exist
    #[error("Failed to compile the proto schema: {detail}")]
    Invalid {
        /// Message of the compiler, which starts with the file and the position if there is one
        detail: String,
    },

    /// An import was refused
    #[error("Failed to resolve the imports of the proto schema")]
    Import {
        /// Which import, and why
        source: protox::Error,
    },

    /// A file uses proto2
    #[error(
        "Only proto3 syntax is supported, but {file} uses proto2. A file without a syntax declaration is \
         proto2: put `syntax = \"proto3\";` on its first line"
    )]
    UnsupportedSyntax {
        /// Name of the file in imports
        file: String,
    },

    /// Two declarations have the same name in the generated file
    #[error("{first} and {second} are both generated as {name}: rename one of them")]
    DuplicateName {
        /// Name in the generated code
        name: String,
        /// Full name of the first declaration
        first: String,
        /// Full name of the second declaration
        second: String,
    },
}

impl From<protox::Error> for ProtobufError {
    fn from(error: protox::Error) -> Self {
        // ~keep Only an error of the resolver names no file. Every other `Debug` form is the message
        // ~keep of the compiler behind `file:line:column`; `Display` leaves the position out.
        if error.file().is_some() {
            Self::Invalid {
                detail: format!("{error:?}"),
            }
        } else {
            Self::Import { source: error }
        }
    }
}

/// An import that leads out of the project root.
#[derive(Debug, Error)]
#[error("Refused the import \"{import}\"")]
struct RefusedImport {
    import: String,
    source: WorkspaceError,
}

/// An import that is not a plain path below an import directory.
#[derive(Debug, Error)]
#[error("{position}: the import \"{import}\" has a part that is empty, `.` or `..`")]
struct InvalidImport {
    /// File, line and column
    position: String,
    import: String,
}

/// Compile the schema in `path`.
///
/// # Errors
///
/// Returns an error if the file cannot be read, is not valid, uses proto2, or has an import that does
/// not exist. See [`parse_proto_schema_in_workspace`] for the directories in which imports are searched.
pub fn parse_proto_schema(path: &Path) -> Result<ProtobufSchema, ProtobufError> {
    parse_proto_schema_in_workspace(path, &[], None)
}

/// Compile the schema in `path`, and refuse an import outside the root of `workspace`.
///
/// An import is searched in the directory of `path`, then in `include_paths`, and at last among the
/// well-known types (`google/protobuf/*.proto`), which need no file.
///
/// # Errors
///
/// Returns an error if a file cannot be read, is not valid or uses proto2, if an import does not exist
/// or leaves the workspace, or if two declarations have the same name in the generated code.
pub fn parse_proto_schema_in_workspace(
    path: &Path,
    include_paths: &[PathBuf],
    workspace: Option<&Workspace>,
) -> Result<ProtobufSchema, ProtobufError> {
    let content = fs::read_to_string(path).map_err(|source| ProtobufError::Read {
        path: path.to_path_buf(),
        source,
    })?;
    compile(SourceFiles {
        root_name: import_name(path, include_paths),
        root_content: content,
        directories: path
            .parent()
            .into_iter()
            .chain(include_paths.iter().map(PathBuf::as_path))
            .map(Path::to_path_buf)
            .collect(),
        workspace: workspace.cloned(),
        well_known: GoogleFileResolver::new(),
    })
}

/// Compile a schema that is not in a file. It can import only the well-known types.
///
/// # Errors
///
/// Returns an error if the schema is not valid, uses proto2 or imports another file.
pub fn parse_proto_schema_string(content: &str) -> Result<ProtobufSchema, ProtobufError> {
    compile(SourceFiles {
        root_name: UNNAMED_FILE.to_owned(),
        root_content: content.to_owned(),
        directories: Vec::new(),
        workspace: None,
        well_known: GoogleFileResolver::new(),
    })
}

/// The name under which another file imports `path`: relative to the include path that holds it.
fn import_name(path: &Path, include_paths: &[PathBuf]) -> String {
    let canonical = |path: &Path| fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let file = canonical(path);
    include_paths
        .iter()
        .filter_map(|include| file.strip_prefix(canonical(include)).ok())
        .find_map(slash_separated)
        .or_else(|| path.file_name().and_then(|name| slash_separated(Path::new(name))))
        .unwrap_or_else(|| UNNAMED_FILE.to_owned())
}

fn slash_separated(path: &Path) -> Option<String> {
    let parts = path
        .components()
        .map(|component| match component {
            Component::Normal(part) => part.to_str(),
            _ => None,
        })
        .collect::<Option<Vec<_>>>()?;
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// Where the compiler finds the files.
struct SourceFiles {
    root_name: String,
    root_content: String,
    directories: Vec<PathBuf>,
    workspace: Option<Workspace>,
    well_known: GoogleFileResolver,
}

impl SourceFiles {
    /// The first file that the import `name` can mean. An import that leaves the workspace is an error.
    fn locate(&self, name: &str) -> Result<Option<PathBuf>, protox::Error> {
        for directory in &self.directories {
            let mut candidate = directory.join(name);
            if let Some(workspace) = &self.workspace {
                candidate = workspace.confine(&candidate).map_err(|source| {
                    protox::Error::new(RefusedImport {
                        import: name.to_owned(),
                        source,
                    })
                })?;
            }
            if candidate.is_file() {
                return Ok(Some(candidate));
            }
        }
        Ok(None)
    }

    /// Replace the error that the parser has for an import such as `../common.proto`.
    ///
    /// The parser refuses it before [`FileResolver::open_file`] can check the workspace, and its message
    /// is about a group name.
    fn explain(&self, error: protox::Error, name: &str, source: &str) -> protox::Error {
        let Some(invalid) = invalid_import(&format!("{error:?}"), name, source) else {
            return error;
        };
        match self.locate(&invalid.import) {
            Ok(_) => protox::Error::new(invalid),
            Err(refused) => refused,
        }
    }
}

impl FileResolver for SourceFiles {
    fn open_file(&self, name: &str) -> Result<File, protox::Error> {
        if name == self.root_name {
            return File::from_source(name, &self.root_content)
                .map_err(|error| self.explain(error, name, &self.root_content));
        }
        let Some(path) = self.locate(name)? else {
            return self.well_known.open_file(name);
        };
        File::open(name, &path).map_err(|error| match fs::read_to_string(&path) {
            Ok(source) => self.explain(error, name, &source),
            Err(_) => error,
        })
    }
}

/// The import that `message` is about, if its path is what is wrong with it.
///
/// `message` starts with `name:line:column:`, the position of the string literal.
fn invalid_import(message: &str, name: &str, source: &str) -> Option<InvalidImport> {
    let mut parts = message.strip_prefix(name)?.strip_prefix(':')?.splitn(3, ':');
    let line: usize = parts.next()?.parse().ok()?;
    let column: usize = parts.next()?.parse().ok()?;
    let line_start: usize = source
        .split_inclusive('\n')
        .take(line.checked_sub(1)?)
        .map(str::len)
        .sum();
    let (before, literal) = source.split_at_checked(line_start.checked_add(column.checked_sub(1)?)?)?;
    let keyword = before.split_whitespace().next_back()?;
    if !matches!(keyword, "import" | "public" | "weak") {
        return None;
    }
    let quote = literal.chars().next().filter(|quote| matches!(quote, '"' | '\''))?;
    let (import, _) = literal.strip_prefix(quote)?.split_once(quote)?;
    // ~keep An escape sequence is not decoded here, so its import keeps the error of the parser.
    let is_invalid = !import.contains('\\') && import.split('/').any(|part| matches!(part, "" | "." | ".."));
    is_invalid.then(|| InvalidImport {
        position: format!("{name}:{line}:{column}"),
        import: import.to_owned(),
    })
}

fn compile(files: SourceFiles) -> Result<ProtobufSchema, ProtobufError> {
    let root_name = files.root_name.clone();
    let mut compiler = Compiler::with_file_resolver(files);
    compiler.open_file(&root_name)?;
    let pool = compiler.descriptor_pool();
    let declarations = Declarations::collect(&pool, &root_name)?;
    let names = declarations.names()?;
    let comments = Comments::read(&pool);
    Ok(SchemaBuilder {
        names: &names,
        comments: &comments,
    }
    .schema(&pool, &root_name, &declarations))
}

fn is_well_known(file: &FileDescriptor) -> bool {
    file.name().starts_with(WELL_KNOWN_DIRECTORY) && file.package_name().starts_with(WELL_KNOWN_PACKAGE)
}

/// Everything that is generated: all declarations of the schema and of its imports, and the well-known
/// types that they use.
#[derive(Default)]
struct Declarations {
    messages: Vec<MessageDescriptor>,
    enums: Vec<EnumDescriptor>,
    services: Vec<ServiceDescriptor>,
    /// Full names of the messages and enums above
    seen: HashSet<String>,
}

impl Declarations {
    fn collect(pool: &DescriptorPool, root_name: &str) -> Result<Self, ProtobufError> {
        let mut declarations = Self::default();
        for file in pool
            .files()
            .filter(|file| file.name() == root_name || !is_well_known(file))
        {
            if file.syntax() != Syntax::Proto3 {
                return Err(ProtobufError::UnsupportedSyntax {
                    file: file.name().to_owned(),
                });
            }
            for message in file.messages() {
                declarations.add_message(message);
            }
            for descriptor in file.enums() {
                declarations.add_enum(descriptor);
            }
            declarations.services.extend(file.services());
        }
        declarations.add_used_types();
        Ok(declarations)
    }

    fn add_message(&mut self, message: MessageDescriptor) {
        if message.is_map_entry() {
            return;
        }
        for nested in message.child_messages() {
            self.add_message(nested);
        }
        for nested in message.child_enums() {
            self.add_enum(nested);
        }
        if self.seen.insert(message.full_name().to_owned()) {
            self.messages.push(message);
        }
    }

    fn add_enum(&mut self, descriptor: EnumDescriptor) {
        if self.seen.insert(descriptor.full_name().to_owned()) {
            self.enums.push(descriptor);
        }
    }

    /// Add the well-known types. The types of all other files are present already.
    fn add_used_types(&mut self) {
        let methods: Vec<_> = self.services.iter().flat_map(ServiceDescriptor::methods).collect();
        for method in methods {
            self.add_used(Kind::Message(method.input()));
            self.add_used(Kind::Message(method.output()));
        }
        let mut index = 0;
        while let Some(message) = self.messages.get(index).cloned() {
            for field in message.fields() {
                self.add_used(field.kind());
            }
            index += 1;
        }
    }

    fn add_used(&mut self, kind: Kind) {
        match kind {
            Kind::Message(entry) if entry.is_map_entry() => self.add_used(entry.map_entry_value_field().kind()),
            // ~keep Without its nested types, which are added when a field uses them.
            Kind::Message(message) => {
                if self.seen.insert(message.full_name().to_owned()) {
                    self.messages.push(message);
                }
            }
            Kind::Enum(descriptor) => self.add_enum(descriptor),
            _ => {}
        }
    }

    /// The name of every declaration in the generated code, by its full name.
    fn names(&self) -> Result<HashMap<String, String>, ProtobufError> {
        let messages = self.messages.iter().map(|it| (it.full_name(), it.package_name()));
        let enums = self.enums.iter().map(|it| (it.full_name(), it.package_name()));
        let services = self.services.iter().map(|it| (it.full_name(), it.package_name()));

        let mut names = HashMap::new();
        let mut taken: HashMap<String, &str> = HashMap::new();
        for (full_name, package) in messages.chain(enums).chain(services) {
            let name = local_name(full_name, package);
            // ~keep The generators write types in this case, so names that differ before it are equal after it.
            let generated = name.to_upper_camel_case();
            if let Some(first) = taken.insert(generated.clone(), full_name) {
                return Err(ProtobufError::DuplicateName {
                    name: generated,
                    first: first.to_owned(),
                    second: full_name.to_owned(),
                });
            }
            names.insert(full_name.to_owned(), name);
        }
        Ok(names)
    }
}

/// `Outer_Inner` for `package.Outer.Inner`.
fn local_name(full_name: &str, package: &str) -> String {
    full_name
        .strip_prefix(package)
        .unwrap_or(full_name)
        .trim_start_matches('.')
        .replace('.', "_")
}

/// The comments in front of declarations, by file and by the path of the declaration in the descriptor.
struct Comments(HashMap<String, HashMap<Vec<i32>, String>>);

impl Comments {
    fn read(pool: &DescriptorPool) -> Self {
        Self(
            pool.files()
                .map(|file| (file.name().to_owned(), Self::of_file(&file)))
                .collect(),
        )
    }

    fn of_file(file: &FileDescriptor) -> HashMap<Vec<i32>, String> {
        file.file_descriptor_proto()
            .source_code_info
            .iter()
            .flat_map(|info| &info.location)
            .filter_map(|location| {
                let text = one_line(location.leading_comments());
                (!text.is_empty()).then(|| (location.path.clone(), text))
            })
            .collect()
    }

    fn get(&self, file: &FileDescriptor, path: &[i32]) -> Option<String> {
        self.0.get(file.name())?.get(path).cloned()
    }
}

/// `text` without line breaks and without the asterisks that decorate a block comment.
fn one_line(text: &str) -> String {
    text.lines()
        .map(|line| line.trim().trim_start_matches('*').trim_start())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

struct SchemaBuilder<'a> {
    names: &'a HashMap<String, String>,
    comments: &'a Comments,
}

impl SchemaBuilder<'_> {
    fn schema(&self, pool: &DescriptorPool, root_name: &str, declarations: &Declarations) -> ProtobufSchema {
        ProtobufSchema {
            package: pool
                .get_file_by_name(root_name)
                .map(|file| file.package_name().to_owned())
                .filter(|package| !package.is_empty()),
            messages: declarations
                .messages
                .iter()
                .map(|message| self.message(message))
                .map(|message| (message.name.clone(), message))
                .collect(),
            services: declarations
                .services
                .iter()
                .map(|service| self.service(service))
                .map(|service| (service.name.clone(), service))
                .collect(),
            enums: declarations
                .enums
                .iter()
                .map(|descriptor| self.enumeration(descriptor))
                .map(|definition| (definition.name.clone(), definition))
                .collect(),
            imports: pool
                .files()
                .map(|file| file.name().to_owned())
                .filter(|name| name != root_name)
                .collect(),
            syntax: "proto3".to_owned(),
            description: None,
        }
    }

    fn name(&self, full_name: &str) -> String {
        self.names
            .get(full_name)
            .cloned()
            .unwrap_or_else(|| local_name(full_name, ""))
    }

    fn message(&self, message: &MessageDescriptor) -> MessageDef {
        MessageDef {
            name: self.name(message.full_name()),
            // ~keep `MessageDescriptor::fields` sorts by number. This is the order of the declaration.
            fields: message
                .descriptor_proto()
                .field
                .iter()
                .filter_map(|field| message.get_field_by_name(field.name()))
                .map(|field| self.field(&field))
                .collect(),
            description: self.comments.get(&message.parent_file(), message.path()),
        }
    }

    fn field(&self, field: &FieldDescriptor) -> FieldDef {
        let kind = field.kind();
        let has_scalar_presence =
            field.supports_presence() && !field.is_required() && !matches!(&kind, Kind::Message(_));
        let label = if field.is_list() {
            FieldLabel::Repeated
        } else if field.containing_oneof().is_some() || has_scalar_presence {
            FieldLabel::Optional
        } else {
            FieldLabel::None
        };
        FieldDef {
            name: field.name().to_owned(),
            number: field.number(),
            field_type: self.field_type(&kind),
            label,
            // ~keep The compiler puts an `optional` field into a oneof of its own, which is not in the source.
            oneof: field
                .containing_oneof()
                .filter(|oneof| !oneof.is_synthetic())
                .map(|oneof| oneof.name().to_owned()),
            description: self.comments.get(&field.parent_file(), field.path()),
        }
    }

    fn field_type(&self, kind: &Kind) -> ProtoType {
        match kind {
            Kind::Double => ProtoType::Double,
            Kind::Float => ProtoType::Float,
            Kind::Int32 => ProtoType::Int32,
            Kind::Int64 => ProtoType::Int64,
            Kind::Uint32 => ProtoType::Uint32,
            Kind::Uint64 => ProtoType::Uint64,
            Kind::Sint32 => ProtoType::Sint32,
            Kind::Sint64 => ProtoType::Sint64,
            Kind::Fixed32 => ProtoType::Fixed32,
            Kind::Fixed64 => ProtoType::Fixed64,
            Kind::Sfixed32 => ProtoType::Sfixed32,
            Kind::Sfixed64 => ProtoType::Sfixed64,
            Kind::Bool => ProtoType::Bool,
            Kind::String => ProtoType::String,
            Kind::Bytes => ProtoType::Bytes,
            Kind::Message(entry) if entry.is_map_entry() => ProtoType::Map(
                Box::new(self.field_type(&entry.map_entry_key_field().kind())),
                Box::new(self.field_type(&entry.map_entry_value_field().kind())),
            ),
            Kind::Message(message) => ProtoType::Message(self.name(message.full_name())),
            Kind::Enum(descriptor) => ProtoType::Enum(self.name(descriptor.full_name())),
        }
    }

    fn enumeration(&self, descriptor: &EnumDescriptor) -> EnumDef {
        let file = descriptor.parent_file();
        EnumDef {
            name: self.name(descriptor.full_name()),
            // ~keep `EnumDescriptor::values` sorts by number. This is the order of the declaration.
            values: descriptor
                .enum_descriptor_proto()
                .value
                .iter()
                .filter_map(|value| descriptor.get_value_by_name(value.name()))
                .map(|value| EnumValue {
                    name: value.name().to_owned(),
                    number: value.number(),
                    description: self.comments.get(&file, value.path()),
                })
                .collect(),
            description: self.comments.get(&file, descriptor.path()),
        }
    }

    fn service(&self, service: &ServiceDescriptor) -> ServiceDef {
        let file = service.parent_file();
        ServiceDef {
            name: self.name(service.full_name()),
            full_name: service.full_name().to_owned(),
            methods: service
                .methods()
                .map(|method| MethodDef {
                    name: method.name().to_owned(),
                    input_type: self.name(method.input().full_name()),
                    output_type: self.name(method.output().full_name()),
                    input_streaming: method.is_client_streaming(),
                    output_streaming: method.is_server_streaming(),
                    description: self.comments.get(&file, method.path()),
                })
                .collect(),
            description: self.comments.get(&file, service.path()),
        }
    }
}

#[cfg(test)]
mod tests;
