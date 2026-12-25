//! Compiling the input schema of a large agent tool, and checking the arguments of its calls.
//!
//! The schema has the shape ADR 0031 gives the input of a tool: an object with a part each for the path, the
//! query and the body. Every benchmark asserts its result before it is timed, and the arguments rotate through
//! a pool, so that a cache of the last few values cannot answer. Run them with
//! `cargo bench --package benchmark-harness --bench tool_schemas`.

use std::hint::black_box;

use criterion::{BatchSize, BenchmarkId, Criterion, Throughput, criterion_group, criterion_main};
use serde_json::{Map, Value, json};
use spikard_core::SchemaValidator;

/// Sections in the body of the schema. A section has seven fields.
const SECTIONS: [usize; 2] = [10, 100];
const POOL_SIZE: usize = 32;

fn section_schema(index: usize) -> Value {
    json!({
        "description": format!("The settings of section {index}"),
        "type": "object",
        "required": ["name", "mode", "limits"],
        "properties": {
            "name": { "type": "string", "minLength": 1, "maxLength": 100, "pattern": "^[a-z][a-z0-9-]*$" },
            "mode": { "enum": ["read", "write", "append"] },
            "retries": { "type": "integer", "minimum": 0, "maximum": 10 },
            "tags": { "type": "array", "maxItems": 20, "items": { "type": "string", "maxLength": 40 } },
            "limits": {
                "type": "object",
                "required": ["rows"],
                "properties": {
                    "rows": { "type": "integer", "minimum": 1, "maximum": 100_000 },
                    "ratio": { "type": "number", "minimum": 0, "maximum": 1 }
                },
                "additionalProperties": false
            }
        },
        "additionalProperties": false
    })
}

/// `title` only makes each compiled schema a different document.
fn tool_schema(title: usize, sections: usize) -> Value {
    let properties: Map<String, Value> = (0..sections)
        .map(|index| (format!("section_{index}"), section_schema(index)))
        .collect();
    let required: Vec<&String> = properties.keys().collect();
    json!({
        "title": format!("Tool {title}"),
        "type": "object",
        "required": ["path", "body"],
        "properties": {
            "path": {
                "type": "object",
                "required": ["workspace"],
                "properties": { "workspace": { "type": "string", "minLength": 1 } },
                "additionalProperties": false
            },
            "query": {
                "type": "object",
                "properties": { "dry_run": { "type": "boolean" } },
                "additionalProperties": false
            },
            "body": {
                "type": "object",
                "required": required,
                "properties": properties,
                "additionalProperties": false
            }
        },
        "additionalProperties": false
    })
}

/// The arguments of a call. `rows` is that of the last section.
fn arguments(seed: usize, sections: usize, rows: usize) -> Value {
    let body: Map<String, Value> = (0..sections)
        .map(|index| {
            let rows = if index + 1 == sections { rows } else { index + 1 };
            let section = json!({
                "name": format!("section-{seed}-{index}"),
                "mode": "append",
                "retries": seed % 10,
                "tags": [format!("tag-{seed}"), "nightly"],
                "limits": { "rows": rows, "ratio": 0.5 }
            });
            (format!("section_{index}"), section)
        })
        .collect();
    json!({ "path": { "workspace": format!("workspace-{seed}") }, "query": { "dry_run": true }, "body": body })
}

fn bytes(value: &Value) -> Throughput {
    Throughput::Bytes(value.to_string().len() as u64)
}

fn benches(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("tool_schema");
    for sections in SECTIONS {
        let validator = SchemaValidator::new(tool_schema(0, sections)).expect("the schema of the tool compiles");

        let valid: Vec<Value> = (0..POOL_SIZE).map(|seed| arguments(seed, sections, 1)).collect();
        for call in &valid {
            validator.validate(call).expect("the arguments match the schema");
        }
        // The one defect is in the last section, and the limit of the schema is above zero.
        let invalid: Vec<Value> = (0..POOL_SIZE).map(|seed| arguments(seed, sections, 0)).collect();
        for call in &invalid {
            let error = validator.validate(call).expect_err("no rows are too few");
            assert_eq!(error.errors.len(), 1, "unexpected errors: {:?}", error.errors);
        }

        let mut title = 0;
        group.throughput(bytes(&tool_schema(0, sections)));
        group.bench_function(BenchmarkId::new("compile", sections), |bencher| {
            bencher.iter_batched(
                || {
                    title += 1;
                    tool_schema(title, sections)
                },
                SchemaValidator::new,
                BatchSize::SmallInput,
            );
        });
        for (name, calls) in [("valid", &valid), ("invalid", &invalid)] {
            let mut cycle = calls.iter().cycle();
            group.throughput(bytes(&calls[0]));
            group.bench_function(BenchmarkId::new(name, sections), |bencher| {
                bencher.iter(|| cycle.next().map(|call| validator.validate(black_box(call))));
            });
        }
    }
    group.finish();
}

criterion_group!(tool_schemas, benches);
criterion_main!(tool_schemas);
