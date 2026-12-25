//! Every variant of a union passes through the generated models and comes back unchanged.
//!
//! The scripts run the validation library that the models import, not a stub of it.

#[path = "support/quality.rs"]
mod quality;

use quality::QualityValidator;
use spikard_cli::codegen::{
    CodegenEngine, CodegenRequest, CodegenTargetKind, DtoConfig, PythonDtoStyle, SchemaKind, TargetLanguage,
    generate_from_openapi,
};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

/// For each type, the values that it accepts and the values that it does not.
const VALUES: &str = r#"{
  "Pet": {
    "accepted": [
      { "kind": "cat", "name": "Tom", "indoor": true },
      { "kind": "kitten", "name": "Kit" },
      { "kind": "dog", "name": "Rex", "trained": false }
    ],
    "rejected": [{ "kind": "bird", "name": "Tweety" }, { "name": "Tom" }, { "kind": "dog" }]
  },
  "Payment": {
    "accepted": [{ "method": "card", "last4": "4242" }, { "method": "cash" }],
    "rejected": [{ "method": "card" }, { "method": "barter" }]
  },
  "Contact": {
    "accepted": [
      { "address": "a@example.com" },
      { "number": "555-0100" },
      { "number": "555-0100", "extension": null }
    ],
    "rejected": [{}, { "address": 7 }, { "number": "555-0100", "extension": 7 }]
  },
  "Reference": { "accepted": ["A-1", 7], "rejected": [[]] },
  "Adoption": {
    "accepted": [
      {
        "pet": { "kind": "dog", "name": "Rex", "trained": true },
        "payment": { "method": "cash" },
        "contact": { "number": "555-0100" },
        "reference": 7,
        "secondContact": { "address": "a@example.com" },
        "note": "Friendly",
        "shelf": "B"
      },
      {
        "pet": { "kind": "kitten", "name": "Kit" },
        "payment": { "method": "card", "last4": "4242" },
        "contact": { "address": "a@example.com" },
        "reference": "A-1",
        "secondContact": null,
        "note": null,
        "shelf": null
      }
    ],
    "rejected": [
      {
        "pet": { "kind": "bird", "name": "Tweety" },
        "payment": { "method": "cash" },
        "contact": { "number": "555-0100" },
        "reference": 7
      }
    ]
  }
}"#;

const PYTHON: &str = r#"import json
from pathlib import Path

import jsonschema
import models
import msgspec


def present(value):
    """The value without its null properties, which a dataclass always has."""
    if isinstance(value, dict):
        return {key: present(item) for key, item in value.items() if item is not None}
    return value


for name, values in json.loads(Path("values.json").read_text()).items():
    type_ = getattr(models, name)
    # The runtime checks a body against this schema before it decodes the body.
    schema = type_.model_json_schema() if hasattr(type_, "model_json_schema") else None
    assert schema or name not in ("Pet", "Payment", "Contact"), name
    if schema:
        validator = jsonschema.Draft202012Validator(schema)
        for value in values["accepted"]:
            validator.validate(value)
        for value in values["rejected"]:
            assert not validator.is_valid(value), (name, value)
    for value in values["accepted"]:
        model = msgspec.convert(value, type=type_, dec_hook=models.decode_union)
        assert present(msgspec.to_builtins(model)) == present(value), (name, value, model)
        assert name == "Reference" or not isinstance(model, dict), (name, model)
    for value in values["rejected"]:
        try:
            model = msgspec.convert(value, type=type_, dec_hook=models.decode_union)
        except msgspec.ValidationError:
            continue
        raise AssertionError((name, value, model))
"#;

const TYPESCRIPT: &str = r#"import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import * as models from "./models.ts";

for (const [name, values] of Object.entries(JSON.parse(readFileSync("values.json", "utf8")))) {
  const schema = models[`${name}Schema`];
  for (const value of values.accepted) {
    assert.deepEqual(schema.parse(value), value);
  }
  for (const value of values.rejected) {
    assert.equal(schema.safeParse(value).success, false, `${name}: ${JSON.stringify(value)}`);
  }
}
"#;

const RUBY: &str = r##"# frozen_string_literal: true

require "json"
require_relative "models"

JSON.parse(File.read("values.json"), symbolize_names: true).each do |name, values|
  type = Object.const_get(name)
  values[:accepted].each do |value|
    model = type[value]
    raise "#{name}: #{value} is not a struct" if value.is_a?(Hash) && !model.is_a?(Dry::Struct)

    plain = model.is_a?(Dry::Struct) ? model.to_h : model
    raise "#{name}: #{plain} is not #{value}" unless plain == value
  end
  values[:rejected].each do |value|
    begin
      model = type[value]
    rescue Dry::Struct::Error, Dry::Types::CoercionError
      next
    end
    raise "#{name}: #{value} was accepted as #{model.inspect}"
  end
end
"##;

const RUST: &str = r#"
#[cfg(test)]
mod round_trip {
    use serde_json::Value;

    /// The value without its null properties, which are not written.
    fn present(value: Value) -> Value {
        match value {
            Value::Object(members) => members
                .into_iter()
                .filter(|(_, member)| !member.is_null())
                .map(|(key, member)| (key, present(member)))
                .collect(),
            value => value,
        }
    }

    fn check<T: serde::de::DeserializeOwned + serde::Serialize>(name: &str) {
        let values: Value = serde_json::from_str(VALUES).expect("the values");
        for value in values[name]["accepted"].as_array().expect("a list") {
            let model: T = serde_json::from_value(value.clone()).expect("an accepted value");
            let written = serde_json::to_value(&model).expect("a value");
            assert_eq!(present(written), present(value.clone()), "{name}");
        }
        for value in values[name]["rejected"].as_array().expect("a list") {
            assert!(serde_json::from_value::<T>(value.clone()).is_err(), "{name} accepts {value}");
        }
    }

    #[test]
    fn every_variant_comes_back() {
        check::<super::Pet>("Pet");
        check::<super::Payment>("Payment");
        check::<super::Contact>("Contact");
        check::<super::Reference>("Reference");
        check::<super::Adoption>("Adoption");
    }

    #[test]
    fn the_tag_selects_the_variant() {
        let pet = |kind: &str| serde_json::from_value(serde_json::json!({ "kind": kind, "name": "Rex" }));
        assert!(matches!(pet("kitten"), Ok(super::Pet::Cat(_))));
        assert!(matches!(pet("dog"), Ok(super::Pet::Dog(_))));
    }
}
"#;

fn schema() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../testing_data/openapi_schemas/unions_3_1.yaml")
}

fn assert_round_trip(language: TargetLanguage, dto: DtoConfig, script: &str) {
    let dir = tempdir().expect("temp dir");
    let output = dir.path().join("api");
    CodegenEngine::execute(CodegenRequest {
        schema_path: schema(),
        schema_kind: SchemaKind::OpenApi,
        target: CodegenTargetKind::Server {
            language,
            output: Some(output.clone()),
        },
        dto: Some(dto),
    })
    .expect("generation should succeed");
    std::fs::write(output.join("values.json"), VALUES).expect("write the values");
    QualityValidator::new(language)
        .run_models(&output, script)
        .unwrap_or_else(|error| panic!("{language:?}: {error}"));
}

#[test]
fn rust_unions_round_trip() {
    let code = generate_from_openapi(&schema(), TargetLanguage::Rust, &DtoConfig::default())
        .expect("generation should succeed")
        .code;
    let tests = RUST.replace("from_str(VALUES)", &format!("from_str(r##\"{VALUES}\"##)"));
    QualityValidator::new(TargetLanguage::Rust)
        .run_rust_tests(&format!("{code}{tests}"))
        .unwrap_or_else(|error| panic!("{error}"));
}

#[test]
fn python_unions_round_trip() {
    for python in [PythonDtoStyle::Msgspec, PythonDtoStyle::Dataclass] {
        let dto = DtoConfig {
            python,
            ..DtoConfig::default()
        };
        assert_round_trip(TargetLanguage::Python, dto, PYTHON);
    }
}

#[test]
fn typescript_unions_round_trip() {
    assert_round_trip(TargetLanguage::TypeScript, DtoConfig::default(), TYPESCRIPT);
}

/// Needs the gem `dry-struct`.
#[test]
fn ruby_unions_round_trip() {
    assert_round_trip(TargetLanguage::Ruby, DtoConfig::default(), RUBY);
}

/// The preview back ends have no type for a union.
#[test]
fn preview_back_ends_report_every_union() {
    for language in [TargetLanguage::Php, TargetLanguage::Elixir] {
        let generated =
            generate_from_openapi(&schema(), language, &DtoConfig::default()).expect("generation should succeed");
        let messages: Vec<&str> = generated
            .diagnostics
            .iter()
            .map(|diagnostic| diagnostic.message.as_str())
            .collect();
        for name in ["Pet", "Payment", "Contact", "Reference", "AdoptionShelf"] {
            let expected = format!("the union `{name}` accepts any value");
            assert!(messages.contains(&expected.as_str()), "{language:?}: {messages:?}");
        }
    }
}
