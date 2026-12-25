use super::*;
use tempfile::{TempDir, tempdir};

/// A directory with `files`, whose names are relative paths.
fn project(files: &[(&str, &str)]) -> TempDir {
    let directory = tempdir().expect("temp dir");
    for (name, content) in files {
        let path = directory.path().join(name);
        fs::create_dir_all(path.parent().expect("parent directory")).expect("create directory");
        fs::write(path, content).expect("write file");
    }
    directory
}

fn parse(declarations: &str) -> ProtobufSchema {
    parse_proto_schema_string(&format!("syntax = \"proto3\";\n\npackage example;\n\n{declarations}\n"))
        .expect("the schema is valid")
}

/// Name, type and label of every field.
fn fields(schema: &ProtobufSchema, message: &str) -> Vec<(String, String, FieldLabel)> {
    schema.messages[message]
        .fields
        .iter()
        .map(|field| (field.name.clone(), field.field_type.as_str(), field.label))
        .collect()
}

fn field(name: &str, field_type: &str, label: FieldLabel) -> (String, String, FieldLabel) {
    (name.to_owned(), field_type.to_owned(), label)
}

fn keys<T>(definitions: &std::collections::BTreeMap<String, T>) -> Vec<&str> {
    definitions.keys().map(String::as_str).collect()
}

#[test]
fn a_message_has_its_fields_in_declaration_order() {
    let schema = parse(
        "message User {\n  string name = 2;\n  optional string phone = 3;\n  repeated string tags = 4;\n  string id = 1;\n}",
    );
    assert_eq!(schema.syntax, "proto3");
    assert_eq!(schema.package.as_deref(), Some("example"));
    assert_eq!(
        fields(&schema, "User"),
        [
            field("name", "string", FieldLabel::None),
            field("phone", "string", FieldLabel::Optional),
            field("tags", "string", FieldLabel::Repeated),
            field("id", "string", FieldLabel::None),
        ]
    );
    let user = &schema.messages["User"];
    assert_eq!(
        user.fields.iter().map(|field| field.number).collect::<Vec<_>>(),
        [2, 3, 4, 1]
    );
    assert!(user.fields.iter().all(|field| field.oneof.is_none()));
}

#[test]
fn every_scalar_type_is_kept() {
    let scalars = [
        "double", "float", "int32", "int64", "uint32", "uint64", "sint32", "sint64", "fixed32", "fixed64", "sfixed32",
        "sfixed64", "bool", "string", "bytes",
    ];
    let declarations: String = scalars
        .iter()
        .enumerate()
        .map(|(index, scalar)| format!("  {scalar} {scalar}_value = {};\n", index + 1))
        .collect();
    let schema = parse(&format!("message Scalars {{\n{declarations}}}"));
    let types: Vec<_> = fields(&schema, "Scalars").into_iter().map(|field| field.1).collect();
    assert_eq!(types, scalars);
}

#[test]
fn a_block_may_be_on_one_line_or_have_its_brace_on_the_next() {
    let schema = parse("message A { string id = 1; int32 n = 2; }\nmessage B\n{\n  A\n    a = 1;\n}");
    assert_eq!(fields(&schema, "A").len(), 2);
    assert_eq!(fields(&schema, "B"), [field("a", "A", FieldLabel::None)]);
}

#[test]
fn the_members_of_a_oneof_are_optional_and_name_it() {
    let schema = parse(
        "message Contact {\n  oneof channel {\n    string email = 1;\n    Address address = 2;\n  }\n  string note = 3;\n}\nmessage Address { string city = 1; }",
    );
    assert_eq!(
        fields(&schema, "Contact"),
        [
            field("email", "string", FieldLabel::Optional),
            field("address", "Address", FieldLabel::Optional),
            field("note", "string", FieldLabel::None),
        ]
    );
    let oneofs: Vec<_> = schema.messages["Contact"]
        .fields
        .iter()
        .map(|field| field.oneof.as_deref())
        .collect();
    assert_eq!(oneofs, [Some("channel"), Some("channel"), None]);
}

#[test]
fn a_map_has_the_types_of_its_keys_and_values() {
    let schema = parse(
        "message Index {\n  map<string, int64> counts = 1;\n  map<int32, Entry> entries = 2;\n  map<bool, Kind> kinds = 3;\n}\nmessage Entry { string id = 1; }\nenum Kind { KIND_UNSPECIFIED = 0; }",
    );
    assert_eq!(
        fields(&schema, "Index"),
        [
            field("counts", "map<string, int64>", FieldLabel::None),
            field("entries", "map<int32, Entry>", FieldLabel::None),
            field("kinds", "map<bool, Kind>", FieldLabel::None),
        ]
    );
    assert_eq!(
        schema.messages["Index"].fields[2].field_type,
        ProtoType::Map(Box::new(ProtoType::Bool), Box::new(ProtoType::Enum("Kind".to_owned())))
    );
    // ~keep The compiler represents a map by an entry message, which is not a type of the schema.
    assert_eq!(keys(&schema.messages), ["Entry", "Index"]);
}

#[test]
fn a_nested_type_is_named_after_the_messages_around_it() {
    let schema = parse(
        "message Outer {\n  enum State { STATE_UNSPECIFIED = 0; }\n  message Inner {\n    message Deep { string id = 1; }\n    Deep deep = 1;\n  }\n  Inner inner = 1;\n  State state = 2;\n}\nmessage Other { Outer.Inner.Deep deep = 1; }",
    );
    assert_eq!(
        keys(&schema.messages),
        ["Other", "Outer", "Outer_Inner", "Outer_Inner_Deep"]
    );
    assert_eq!(keys(&schema.enums), ["Outer_State"]);
    assert_eq!(
        fields(&schema, "Outer"),
        [
            field("inner", "Outer_Inner", FieldLabel::None),
            field("state", "Outer_State", FieldLabel::None),
        ]
    );
    assert_eq!(
        fields(&schema, "Other"),
        [field("deep", "Outer_Inner_Deep", FieldLabel::None)]
    );
}

#[test]
fn an_enum_keeps_its_declaration_order_and_its_negative_values() {
    let schema = parse("enum Level {\n  LEVEL_UNSPECIFIED = 0;\n  LEVEL_HIGH = 2;\n  LEVEL_LOW = -1;\n}");
    let values: Vec<_> = schema.enums["Level"]
        .values
        .iter()
        .map(|value| (value.name.as_str(), value.number))
        .collect();
    assert_eq!(values, [("LEVEL_UNSPECIFIED", 0), ("LEVEL_HIGH", 2), ("LEVEL_LOW", -1)]);
}

#[test]
fn a_service_has_all_four_streaming_modes() {
    let schema = parse(
        "message Ping { string id = 1; }\nservice Echo {\n  rpc Unary(Ping) returns (Ping);\n  rpc Server(Ping) returns (stream Ping);\n  rpc Client(stream Ping) returns (Ping);\n  rpc Both(stream Ping) returns (stream Ping) {}\n}",
    );
    let service = &schema.services["Echo"];
    assert_eq!(service.full_name, "example.Echo");
    let modes: Vec<_> = service
        .methods
        .iter()
        .map(|method| (method.name.as_str(), method.input_streaming, method.output_streaming))
        .collect();
    assert_eq!(
        modes,
        [
            ("Unary", false, false),
            ("Server", false, true),
            ("Client", true, false),
            ("Both", true, true),
        ]
    );
    assert_eq!(service.methods[0].input_type, "Ping");
    assert_eq!(service.methods[0].output_type, "Ping");
}

#[test]
fn a_comment_in_front_of_a_declaration_is_its_description() {
    let schema = parse(
        "// Detached.\n\n// A person\n// with an account\nmessage User {\n  /**\n   * Stable identifier\n   */\n  string id = 1;\n  string name = 2;\n}\n// How it is\nenum State {\n  // Not known\n  STATE_UNSPECIFIED = 0;\n}\n// Finds people\nservice Users {\n  // Finds one\n  rpc Get(User) returns (User);\n}",
    );
    let user = &schema.messages["User"];
    assert_eq!(user.description.as_deref(), Some("A person with an account"));
    assert_eq!(user.fields[0].description.as_deref(), Some("Stable identifier"));
    assert_eq!(user.fields[1].description, None);
    let state = &schema.enums["State"];
    assert_eq!(state.description.as_deref(), Some("How it is"));
    assert_eq!(state.values[0].description.as_deref(), Some("Not known"));
    let users = &schema.services["Users"];
    assert_eq!(users.description.as_deref(), Some("Finds people"));
    assert_eq!(users.methods[0].description.as_deref(), Some("Finds one"));
}

#[test]
fn well_known_types_need_no_file_and_only_the_used_ones_are_present() {
    let schema = parse_proto_schema_string(
        "syntax = \"proto3\";\nimport \"google/protobuf/struct.proto\";\nimport \"google/protobuf/timestamp.proto\";\nimport \"google/protobuf/wrappers.proto\";\nmessage Event {\n  google.protobuf.Timestamp at = 1;\n  google.protobuf.Struct data = 2;\n}\n",
    )
    .expect("the schema is valid");
    assert_eq!(schema.package, None);
    assert_eq!(
        keys(&schema.messages),
        ["Event", "ListValue", "Struct", "Timestamp", "Value"]
    );
    assert_eq!(keys(&schema.enums), ["NullValue"]);
    assert_eq!(
        fields(&schema, "Event"),
        [
            field("at", "Timestamp", FieldLabel::None),
            field("data", "Struct", FieldLabel::None),
        ]
    );
    assert_eq!(
        fields(&schema, "Timestamp"),
        [
            field("seconds", "int64", FieldLabel::None),
            field("nanos", "int32", FieldLabel::None),
        ]
    );
    assert_eq!(
        fields(&schema, "Struct"),
        [field("fields", "map<string, Value>", FieldLabel::None)]
    );
}

#[test]
fn a_well_known_type_of_a_method_is_present() {
    let schema = parse_proto_schema_string(
        "syntax = \"proto3\";\nimport \"google/protobuf/empty.proto\";\nservice Jobs { rpc Run(google.protobuf.Empty) returns (google.protobuf.Empty); }\n",
    )
    .expect("the schema is valid");
    assert_eq!(keys(&schema.messages), ["Empty"]);
    assert_eq!(schema.services["Jobs"].full_name, "Jobs");
    assert_eq!(schema.services["Jobs"].methods[0].input_type, "Empty");
}

/// Custom options extend messages of `descriptor.proto`, which is a proto2 file.
#[test]
fn custom_options_are_accepted() {
    let schema = parse_proto_schema_string(
        "syntax = \"proto3\";\nimport \"google/protobuf/descriptor.proto\";\nextend google.protobuf.FieldOptions { bool secret = 50001; }\nmessage Login { string password = 1 [(secret) = true]; }\n",
    )
    .expect("the schema is valid");
    assert_eq!(keys(&schema.messages), ["Login"]);
}

#[test]
fn imports_are_searched_next_to_the_schema_and_in_the_include_paths() {
    let directory = project(&[
        (
            "api/service.proto",
            "syntax = \"proto3\";\npackage example;\nimport \"local.proto\";\nimport \"common/types.proto\";\nmessage UsesShared {\n  common.SharedType shared = 1;\n  Local local = 2;\n}\n",
        ),
        (
            "api/local.proto",
            "syntax = \"proto3\";\npackage example;\nmessage Local { string id = 1; }\n",
        ),
        (
            "shared/common/types.proto",
            "syntax = \"proto3\";\npackage common;\nmessage SharedType { string id = 1; }\nservice Lookup { rpc Get(SharedType) returns (SharedType); }\n",
        ),
    ]);
    let schema = parse_proto_schema_in_workspace(
        &directory.path().join("api/service.proto"),
        &[directory.path().join("shared")],
        None,
    )
    .expect("the imports resolve");

    assert_eq!(schema.package.as_deref(), Some("example"));
    assert_eq!(schema.imports, ["local.proto", "common/types.proto"]);
    assert_eq!(keys(&schema.messages), ["Local", "SharedType", "UsesShared"]);
    assert_eq!(
        fields(&schema, "UsesShared"),
        [
            field("shared", "SharedType", FieldLabel::None),
            field("local", "Local", FieldLabel::None),
        ]
    );
    // ~keep The service is called by the name of its own package, not of the package that imports it.
    assert_eq!(schema.services["Lookup"].full_name, "common.Lookup");
}

#[test]
fn an_import_that_does_not_exist_is_an_error_that_names_it() {
    let schema = "syntax = \"proto3\";\nimport \"missing/types.proto\";\nmessage User { string id = 1; }\n";
    let directory = project(&[
        ("service.proto", schema),
        ("outer.proto", "syntax = \"proto3\";\nimport \"service.proto\";\n"),
    ]);

    let errors = [
        parse_proto_schema_string(schema).expect_err("no such import"),
        parse_proto_schema(&directory.path().join("service.proto")).expect_err("no such import"),
        parse_proto_schema(&directory.path().join("outer.proto")).expect_err("no such indirect import"),
    ];
    for (error, file) in errors.iter().zip(["schema.proto", "service.proto", "service.proto"]) {
        let message = error.to_string();
        assert!(matches!(error, ProtobufError::Invalid { .. }), "{message}");
        assert!(message.contains("import 'missing/types.proto' not found"), "{message}");
        assert!(message.contains(&format!("{file}:2:")), "{message}");
    }
}

#[test]
fn an_unknown_well_known_file_is_an_error() {
    let error = parse_proto_schema_string("syntax = \"proto3\";\nimport \"google/protobuf/timestmap.proto\";\n")
        .expect_err("no such import");
    assert!(error.to_string().contains("google/protobuf/timestmap.proto"), "{error}");
}

#[test]
fn a_type_that_is_not_declared_is_an_error() {
    let error = parse_proto_schema_string("syntax = \"proto3\";\nmessage User { Address address = 1; }\n")
        .expect_err("no such type");
    let message = error.to_string();
    assert!(message.contains("Address"), "{message}");
    assert!(message.contains("schema.proto:2:"), "{message}");
}

#[test]
fn an_import_with_parent_directories_is_an_error() {
    let error = parse_proto_schema_string("syntax = \"proto3\";\nimport \"../secret.proto\";\n")
        .expect_err("imports are relative to an import directory");
    assert!(matches!(error, ProtobufError::Import { .. }), "{error:?}");
    let message = format!("{:#}", anyhow::Error::from(error));
    assert!(
        message.contains("schema.proto:2:8: the import \"../secret.proto\""),
        "{message}"
    );
}

#[test]
fn an_import_with_parent_directories_is_refused_if_it_leaves_the_workspace() {
    let directory = project(&[
        ("secret.proto", "syntax = \"proto3\";\n"),
        ("work/common.proto", "syntax = \"proto3\";\n"),
        (
            "work/api/outside.proto",
            "syntax = \"proto3\";\nimport public '../../secret.proto';\n",
        ),
        (
            "work/api/indirect.proto",
            "syntax = \"proto3\";\nimport \"outside.proto\";\n",
        ),
        (
            "work/api/inside.proto",
            "syntax = \"proto3\";\nimport\n  \"../common.proto\";\n",
        ),
        (
            "work/api/comment.proto",
            "syntax = \"proto3\";\n// import \"../../secret.proto\";\nmessage {}\n",
        ),
    ]);
    let workspace = Workspace::at(&directory.path().join("work")).expect("the root exists");
    let refusal = |file: &str| {
        let path = workspace.root().join("api").join(file);
        let error = parse_proto_schema_in_workspace(&path, &[], Some(&workspace)).expect_err(file);
        let error = anyhow::Error::from(error);
        let is_outside = error
            .chain()
            .filter_map(|cause| cause.downcast_ref::<WorkspaceError>())
            .any(|refusal| matches!(refusal, WorkspaceError::OutsideRoot { .. }));
        (is_outside, format!("{error:#}"))
    };

    for file in ["outside.proto", "indirect.proto"] {
        let (is_outside, message) = refusal(file);
        assert!(is_outside, "{file}: {message}");
        assert!(message.contains("\"../../secret.proto\""), "{file}: {message}");
    }
    let (is_outside, message) = refusal("inside.proto");
    assert!(!is_outside, "{message}");
    assert!(
        message.contains("inside.proto:3:3: the import \"../common.proto\""),
        "{message}"
    );
    let (is_outside, message) = refusal("comment.proto");
    assert!(!is_outside, "{message}");
    assert!(message.contains("comment.proto:3:"), "{message}");
}

/// The language has no `..` in imports, so a valid import can leave the workspace only by a link.
#[cfg(unix)]
#[test]
fn an_import_cannot_leave_the_workspace() {
    let directory = project(&[
        (
            "work/service.proto",
            "syntax = \"proto3\";\nimport \"link/secret.proto\";\n",
        ),
        ("outside/secret.proto", "syntax = \"proto3\";\n"),
    ]);
    let work = directory.path().join("work");
    std::os::unix::fs::symlink(directory.path().join("outside"), work.join("link")).expect("link");
    let schema = work.join("service.proto");
    parse_proto_schema(&schema).expect("the import resolves without a workspace");

    let workspace = Workspace::at(&work).expect("the root exists");
    let error = parse_proto_schema_in_workspace(&workspace.root().join("service.proto"), &[], Some(&workspace))
        .expect_err("the import leaves the workspace");
    assert!(matches!(error, ProtobufError::Import { .. }), "{error:?}");
    let error = anyhow::Error::from(error);
    let refusal = error.chain().find_map(|cause| cause.downcast_ref::<WorkspaceError>());
    assert!(matches!(refusal, Some(WorkspaceError::OutsideRoot { .. })), "{error:#}");
    assert!(format!("{error:#}").contains("link/secret.proto"), "{error:#}");
}

#[test]
fn proto2_is_rejected_in_the_schema_and_in_an_import() {
    let error = parse_proto_schema_string("syntax = \"proto2\";\nmessage User { required string id = 1; }\n")
        .expect_err("proto2 is not supported");
    let message = error.to_string();
    assert!(message.contains("Only proto3 syntax is supported"), "{message}");
    assert!(message.contains("schema.proto uses proto2"), "{message}");

    let undeclared = parse_proto_schema_string("message User { optional string id = 1; }\n")
        .expect_err("no syntax declaration means proto2");
    assert!(matches!(undeclared, ProtobufError::UnsupportedSyntax { .. }));

    let directory = project(&[
        ("service.proto", "syntax = \"proto3\";\nimport \"old.proto\";\n"),
        ("old.proto", "syntax = \"proto2\";\n"),
    ]);
    let imported = parse_proto_schema(&directory.path().join("service.proto")).expect_err("proto2 is not supported");
    assert!(
        matches!(&imported, ProtobufError::UnsupportedSyntax { file } if file == "old.proto"),
        "{imported}"
    );
}

#[test]
fn declarations_with_one_generated_name_are_an_error() {
    let nested =
        parse_proto_schema_string("syntax = \"proto3\";\nmessage Outer { message Inner {} }\nmessage OuterInner {}\n")
            .expect_err("both are OuterInner");
    assert_eq!(
        nested.to_string(),
        "Outer.Inner and OuterInner are both generated as OuterInner: rename one of them"
    );

    let directory = project(&[
        (
            "service.proto",
            "syntax = \"proto3\";\npackage example;\nimport \"common.proto\";\nmessage User { common.User base = 1; }\n",
        ),
        (
            "common.proto",
            "syntax = \"proto3\";\npackage common;\nmessage User { string id = 1; }\n",
        ),
    ]);
    let imported = parse_proto_schema(&directory.path().join("service.proto")).expect_err("two users");
    let message = imported.to_string();
    assert!(
        message.contains("common.User") && message.contains("example.User"),
        "{message}"
    );
}

#[test]
fn a_schema_that_does_not_exist_is_a_read_error() {
    let directory = project(&[]);
    let error = parse_proto_schema(&directory.path().join("missing.proto")).expect_err("no such file");
    assert!(matches!(error, ProtobufError::Read { .. }), "{error}");
}
