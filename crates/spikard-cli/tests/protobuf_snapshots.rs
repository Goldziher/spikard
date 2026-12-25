//! Generates code from every schema in `testing_data/protobuf/schemas`.
//!
//! The snapshots are in `tests/fixtures/protobuf`: what the generators read (`<schema>.json`) and the
//! code for each language. After an intended change, rewrite them with
//! `SPIKARD_UPDATE_SNAPSHOTS=1 cargo test -p spikard-cli --test protobuf_snapshots` and review the diff.

use spikard_cli::codegen::{
    CodegenEngine, CodegenRequest, CodegenTargetKind, FieldLabel, ProtoType, ProtobufSchema, SchemaKind,
    TargetLanguage, parse_proto_schema,
};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::tempdir;

const UPDATE_VARIABLE: &str = "SPIKARD_UPDATE_SNAPSHOTS";

const SCHEMAS: [&str; 5] = [
    "map.proto",
    "nested_messages.proto",
    "oneof.proto",
    "streaming.proto",
    "well_known_types.proto",
];

/// Languages with the extension of their snapshots.
const LANGUAGES: [(TargetLanguage, &str); 6] = [
    (TargetLanguage::Python, "py"),
    (TargetLanguage::TypeScript, "ts"),
    (TargetLanguage::Rust, "rs"),
    (TargetLanguage::Ruby, "rb"),
    (TargetLanguage::Php, "php"),
    (TargetLanguage::Elixir, "ex"),
];

fn schema_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/protobuf/schemas")
}

fn snapshot_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/protobuf")
}

fn file_names(directory: &Path) -> BTreeSet<String> {
    fs::read_dir(directory)
        .unwrap_or_else(|error| panic!("read {}: {error}", directory.display()))
        .map(|entry| {
            entry
                .expect("directory entry")
                .file_name()
                .into_string()
                .expect("UTF-8 name")
        })
        .collect()
}

fn parse(name: &str) -> ProtobufSchema {
    parse_proto_schema(&schema_dir().join(name)).unwrap_or_else(|error| panic!("{name}: {error}"))
}

fn generate(schema_path: PathBuf, language: TargetLanguage) -> anyhow::Result<String> {
    let directory = tempdir()?;
    let output = directory.path().join("generated.out");
    CodegenEngine::execute(CodegenRequest {
        schema_path,
        schema_kind: SchemaKind::Protobuf,
        target: CodegenTargetKind::Protobuf {
            language,
            output: output.clone(),
            target: "all".to_string(),
            include_paths: Vec::new(),
        },
        dto: None,
    })?;
    Ok(fs::read_to_string(output)?)
}

fn code(name: &str, language: TargetLanguage) -> String {
    generate(schema_dir().join(name), language).unwrap_or_else(|error| panic!("{name} {language:?}: {error:#}"))
}

/// Every snapshot as file name and content.
fn rendered() -> Vec<(String, String)> {
    let mut snapshots = Vec::new();
    for name in SCHEMAS {
        let mut schema = serde_json::to_string_pretty(&parse(name)).expect("the schema serialises");
        schema.push('\n');
        snapshots.push((format!("{name}.json"), schema));
        for (language, extension) in LANGUAGES {
            snapshots.push((format!("{name}.{extension}"), code(name, language)));
        }
    }
    snapshots
}

#[test]
fn every_schema_matches_its_snapshots() {
    let updating = std::env::var_os(UPDATE_VARIABLE).is_some();
    if updating {
        fs::create_dir_all(snapshot_dir()).expect("create the snapshot directory");
    }
    let mut stale = Vec::new();
    for (name, actual) in rendered() {
        let path = snapshot_dir().join(&name);
        if updating {
            fs::write(&path, actual).expect("write snapshot");
            continue;
        }
        let Ok(expected) = fs::read_to_string(&path) else {
            stale.push(format!("{name}: no snapshot"));
            continue;
        };
        let expected = expected.replace("\r\n", "\n");
        if expected != actual {
            let line = expected
                .lines()
                .zip(actual.lines())
                .position(|(expected, actual)| expected != actual)
                .map_or_else(
                    || "one is a prefix of the other".to_string(),
                    |line| format!("line {}", line + 1),
                );
            stale.push(format!("{name}: {line}"));
        }
    }
    assert!(stale.is_empty(), "stale snapshots:\n{}", stale.join("\n"));
}

#[test]
fn every_schema_is_tested_and_every_snapshot_has_a_schema() {
    let schemas: BTreeSet<_> = SCHEMAS.iter().map(ToString::to_string).collect();
    assert_eq!(file_names(&schema_dir()), schemas);

    if std::env::var_os(UPDATE_VARIABLE).is_some() {
        // The test above is writing the files.
        return;
    }
    let mut expected = BTreeSet::new();
    for name in SCHEMAS {
        expected.insert(format!("{name}.json"));
        expected.extend(LANGUAGES.iter().map(|(_, extension)| format!("{name}.{extension}")));
    }
    assert_eq!(file_names(&snapshot_dir()), expected);
}

/// The snapshots only show that the output did not change. This shows that it has the constructs.
#[test]
fn the_schemas_hold_the_constructs_that_they_are_named_after() {
    let oneof = parse("oneof.proto");
    let members: Vec<_> = oneof.messages["Contact"]
        .fields
        .iter()
        .filter(|field| field.oneof.as_deref() == Some("channel"))
        .map(|field| (field.name.as_str(), field.label))
        .collect();
    assert_eq!(
        members,
        [
            ("email", FieldLabel::Optional),
            ("address", FieldLabel::Optional),
            ("phone", FieldLabel::Optional),
            ("fallback", FieldLabel::Optional),
        ]
    );

    let map = parse("map.proto");
    let maps = map.messages["Inventory"]
        .fields
        .iter()
        .filter(|field| matches!(field.field_type, ProtoType::Map(..)))
        .count();
    assert_eq!(maps, 3);

    let nested = parse("nested_messages.proto");
    let names: Vec<_> = nested.messages.keys().map(String::as_str).collect();
    assert_eq!(names, ["Order", "Order_Line", "Order_Line_Discount", "Refund"]);

    let well_known = parse("well_known_types.proto");
    for name in [
        "Any",
        "Duration",
        "Empty",
        "FieldMask",
        "StringValue",
        "Struct",
        "Timestamp",
        "Value",
    ] {
        assert!(well_known.messages.contains_key(name), "{name}");
    }
    assert!(!well_known.messages.contains_key("BoolValue"), "no message uses it");

    let streaming = parse("streaming.proto");
    let modes: BTreeSet<_> = streaming.services["Telemetry"]
        .methods
        .iter()
        .map(|method| (method.input_streaming, method.output_streaming))
        .collect();
    assert_eq!(modes.len(), 4);
}

fn assert_contains(name: &str, cases: [(TargetLanguage, &[&str]); 6]) {
    for (language, expected) in cases {
        let code = code(name, language);
        for text in expected {
            assert!(code.contains(text), "{name} {language:?} lacks {text:?}:\n{code}");
        }
    }
}

#[test]
fn a_map_is_a_dictionary_in_every_language() {
    assert_contains(
        "map.proto",
        [
            (
                TargetLanguage::Python,
                &["stock: dict[str, int]", "items: dict[int, Item] | None = None"],
            ),
            (
                TargetLanguage::TypeScript,
                &["stock: Map<string, bigint>;", "items: Map<number, Item>;"],
            ),
            (
                TargetLanguage::Rust,
                &[
                    "pub stock: std::collections::HashMap<String, i64>,",
                    "pub items: std::collections::HashMap<i32, Item>,",
                ],
            ),
            (
                TargetLanguage::Ruby,
                &["@return [Hash{String => Integer}]", "@return [Hash{Integer => Item}]"],
            ),
            (
                TargetLanguage::Php,
                &["/** @var array<string, int> */", "/** @var array<int, Item> */"],
            ),
            (
                TargetLanguage::Elixir,
                &[
                    "stock: %{optional(String.t()) => integer()}",
                    "items: %{optional(integer()) => Fixtures.Maps.Item.t()}",
                    "items: %{},",
                ],
            ),
        ],
    );
}

#[test]
fn the_member_of_a_oneof_may_be_unset_in_every_language() {
    assert_contains(
        "oneof.proto",
        [
            (
                TargetLanguage::Python,
                &["email: str | None", "Member of the oneof channel"],
            ),
            (
                TargetLanguage::TypeScript,
                &["email?: string | null;", "Member of the oneof channel"],
            ),
            (
                TargetLanguage::Rust,
                &["pub address: Option<Address>,", "Member of the oneof channel"],
            ),
            (
                TargetLanguage::Ruby,
                &["@return [String?]", "Member of the oneof channel"],
            ),
            (
                TargetLanguage::Php,
                &["protected ?Address $address = null;", "Member of the oneof channel"],
            ),
            (TargetLanguage::Elixir, &["email: String.t() | nil"]),
        ],
    );
}

#[test]
fn a_nested_type_is_declared_and_used_under_one_name() {
    assert_contains(
        "nested_messages.proto",
        [
            (
                TargetLanguage::Python,
                &["class OrderLineDiscount(", "discount: OrderLineDiscount"],
            ),
            (
                TargetLanguage::TypeScript,
                &["export interface OrderLine {", "lines: OrderLine[];"],
            ),
            (
                TargetLanguage::Rust,
                &["pub enum OrderState {", "pub state: OrderState,"],
            ),
            (TargetLanguage::Ruby, &["class OrderLine\n", "[Array<OrderLine>]"]),
            (
                TargetLanguage::Php,
                &[
                    r"class OrderLine extends \Google\Protobuf\Internal\Message",
                    "@var list<OrderLine>",
                ],
            ),
            (
                TargetLanguage::Elixir,
                &[
                    "defmodule Fixtures.Nested.OrderLine do",
                    "[Fixtures.Nested.OrderLine.t()]",
                ],
            ),
        ],
    );
}

#[test]
fn messages_enums_and_services_are_sorted_whatever_the_source_order_is() {
    let declarations = [
        "message Beta { string id = 1; }\n",
        "message Alpha { string id = 1; }\n",
        "enum Second { SECOND_UNSPECIFIED = 0; }\n",
        "enum First { FIRST_UNSPECIFIED = 0; }\n",
        "service Zulu { rpc Get(Alpha) returns (Beta); }\n",
        "service Yankee { rpc Get(Alpha) returns (Beta); }\n",
    ];
    let directory = tempdir().expect("temp dir");
    let schema = |folder: &str, body: String| {
        let folder = directory.path().join(folder);
        fs::create_dir(&folder).expect("create directory");
        // ~keep The header of the output has the name of the schema, so both have the same one.
        let path = folder.join("order.proto");
        fs::write(&path, format!("syntax = \"proto3\";\npackage order;\n{body}")).expect("write schema");
        path
    };
    let forward = schema("forward", declarations.concat());
    let backward = schema(
        "backward",
        declarations.iter().rev().copied().collect::<Vec<_>>().concat(),
    );

    for (language, _) in LANGUAGES {
        let expected = generate(forward.clone(), language).expect("the schema is valid");
        let actual = generate(backward.clone(), language).expect("the schema is valid");
        assert_eq!(actual, expected, "{language:?}");
        let position = |name: &str| {
            expected
                .find(name)
                .unwrap_or_else(|| panic!("{language:?} lacks {name}"))
        };
        assert!(position("Alpha") < position("Beta"), "{language:?}");
        assert!(position("First") < position("Second"), "{language:?}");
        assert!(position("Yankee") < position("Zulu"), "{language:?}");
    }
}

#[test]
fn an_import_that_does_not_exist_stops_the_generation() {
    let directory = tempdir().expect("temp dir");
    let path = directory.path().join("service.proto");
    fs::write(
        &path,
        "syntax = \"proto3\";\nimport \"missing/types.proto\";\nmessage User { string id = 1; }\n",
    )
    .expect("write schema");
    let error = generate(path, TargetLanguage::Python).expect_err("the import does not exist");
    assert!(
        format!("{error:#}").contains("import 'missing/types.proto' not found"),
        "{error:#}"
    );
}
