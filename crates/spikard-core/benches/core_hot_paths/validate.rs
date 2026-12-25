//! JSON Schema validation of bodies and parameters, and the cost of compiling the schemas.

use crate::{POOL_SIZE, counting};
use criterion::measurement::WallTime;
use criterion::{BenchmarkGroup, BenchmarkId, Criterion};
use serde_json::{Value, json};
use spikard_core::{ParameterValidator, SchemaValidator, ValidationError};
use std::collections::HashMap;
use std::hint::black_box;
use uuid::Uuid;

const BODY_SIZES: [(&str, usize); 2] = [("1kb", 1_024), ("100kb", 100 * 1_024)];

/// Keeps the SKUs of two orders apart: more than the items in the largest body.
const SKUS_PER_ORDER: usize = 10_000;

fn id(seed: usize) -> String {
    Uuid::from_u128(0x6f1c_2f0a_9d3e_4b52_8a41_0000_0000_0000 + seed as u128).to_string()
}

/// `title` only makes each compiled schema a different document.
fn order_schema(title: usize) -> Value {
    json!({
        "title": format!("Order {title}"),
        "type": "object",
        "required": ["id", "customer", "items"],
        "properties": {
            "id": { "type": "string", "format": "uuid" },
            "customer": {
                "type": "object",
                "required": ["name", "email"],
                "properties": {
                    "name": { "type": "string", "minLength": 1, "maxLength": 100 },
                    "email": { "type": "string", "format": "email" }
                }
            },
            "items": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["sku", "quantity", "price"],
                    "properties": {
                        "sku": { "type": "string", "pattern": "^SKU-[0-9]{8}$" },
                        "quantity": { "type": "integer", "minimum": 1, "maximum": 1000 },
                        "price": { "type": "number", "exclusiveMinimum": 0 },
                        "note": { "type": "string", "maxLength": 200 }
                    }
                }
            }
        }
    })
}

/// An order whose items serialize to at least `min_bytes`, and to at most one item more.
fn order(seed: usize, min_bytes: usize) -> Value {
    let mut items = Vec::new();
    let mut item_bytes = 0;
    while item_bytes < min_bytes {
        let index = items.len();
        let item = json!({
            "sku": format!("SKU-{:08}", seed * SKUS_PER_ORDER + index),
            "quantity": index % 100 + 1,
            "price": 19.99,
            "note": "Leave at the front desk"
        });
        item_bytes += item.to_string().len();
        items.push(item);
    }
    json!({
        "id": id(seed),
        "customer": { "name": format!("Customer {seed}"), "email": format!("customer{seed}@example.com") },
        "items": items
    })
}

/// The same order with one defect in its last item, so the whole body is walked before it is found.
fn invalid_order(seed: usize, min_bytes: usize) -> Value {
    let mut order = order(seed, min_bytes);
    if let Some(item) = order["items"].as_array_mut().and_then(|items| items.last_mut()) {
        item["quantity"] = json!(0);
    }
    order
}

fn assert_rejects_last_quantity(validator: &SchemaValidator, order: &Value) {
    let last = order["items"].as_array().map_or(0, Vec::len) - 1;
    let ValidationError { errors } = validator
        .validate(order)
        .expect_err("a zero quantity breaks the schema's minimum");
    assert_eq!(errors.len(), 1, "unexpected errors: {errors:?}");
    assert_eq!(errors[0].error_type, "greater_than_equal");
    assert_eq!(errors[0].loc, ["body", "items", last.to_string().as_str(), "quantity"]);
}

/// The minimum and maximum keep this schema off the validator's shortcut for purely structural ones.
fn parameter_schema(title: usize) -> Value {
    json!({
        "title": format!("Parameters {title}"),
        "type": "object",
        "required": ["item_id", "limit", "active", "tags", "x_request_id", "session"],
        "properties": {
            "item_id": { "type": "string", "format": "uuid", "source": "path" },
            "limit": { "type": "integer", "minimum": 1, "maximum": 100, "source": "query" },
            "active": { "type": "boolean", "source": "query" },
            "tags": { "type": "array", "items": { "type": "string" }, "source": "query" },
            "x_request_id": { "type": "string", "source": "header" },
            "session": { "type": "string", "source": "cookie" }
        }
    })
}

/// What request extraction hands to the parameter validator.
struct Parameters {
    query: Value,
    raw_query: HashMap<String, Vec<String>>,
    path: HashMap<String, String>,
    headers: HashMap<String, String>,
    cookies: HashMap<String, String>,
}

impl Parameters {
    fn new(seed: usize, limit: &str) -> Self {
        let tags = [format!("tag-{seed}"), "sale".to_string()];
        Self {
            query: json!({ "limit": limit, "active": true, "tags": tags }),
            raw_query: HashMap::from([
                ("limit".to_string(), vec![limit.to_string()]),
                ("active".to_string(), vec!["true".to_string()]),
                ("tags".to_string(), tags.to_vec()),
            ]),
            path: HashMap::from([("item_id".to_string(), id(seed))]),
            headers: HashMap::from([("x-request-id".to_string(), format!("request-{seed}"))]),
            cookies: HashMap::from([("session".to_string(), format!("session-{seed}"))]),
        }
    }

    fn validate(&self, validator: &ParameterValidator) -> Result<Value, ValidationError> {
        validator.validate_and_extract(&self.query, &self.raw_query, &self.path, &self.headers, &self.cookies)
    }
}

fn assert_accepts_parameters(validator: &ParameterValidator, seed: usize) {
    let limit = seed + 1;
    let validated = Parameters::new(seed, &limit.to_string())
        .validate(validator)
        .expect("the parameters match the schema");
    assert_eq!(
        validated,
        json!({
            "item_id": id(seed),
            "limit": limit,
            "active": true,
            "tags": [format!("tag-{seed}"), "sale"],
            "x_request_id": format!("request-{seed}"),
            "session": format!("session-{seed}")
        })
    );
}

fn bench_bodies(group: &mut BenchmarkGroup<'_, WallTime>) {
    let validator = SchemaValidator::new(order_schema(0)).expect("the order schema compiles");

    for (label, min_bytes) in BODY_SIZES {
        let orders: Vec<Value> = (0..POOL_SIZE).map(|seed| order(seed, min_bytes)).collect();
        for order in &orders {
            validator.validate(order).expect("the order matches the schema");
        }
        let mut order_cycle = orders.iter().cycle();
        group.bench_function(BenchmarkId::new("valid", label), |bencher| {
            counting::iter(bencher, || {
                order_cycle.next().map(|order| validator.validate(black_box(order)))
            });
        });

        let orders: Vec<Value> = (0..POOL_SIZE).map(|seed| invalid_order(seed, min_bytes)).collect();
        for order in &orders {
            assert_rejects_last_quantity(&validator, order);
        }
        let mut order_cycle = orders.iter().cycle();
        group.bench_function(BenchmarkId::new("invalid", label), |bencher| {
            counting::iter(bencher, || {
                order_cycle.next().map(|order| validator.validate(black_box(order)))
            });
        });
    }
}

fn bench_parameters(group: &mut BenchmarkGroup<'_, WallTime>) {
    let validator = ParameterValidator::new(parameter_schema(0)).expect("the parameter schema compiles");

    let valid: Vec<Parameters> = (0..POOL_SIZE)
        .map(|seed| Parameters::new(seed, &(seed + 1).to_string()))
        .collect();
    assert_accepts_parameters(&validator, 0);
    let mut parameter_cycle = valid.iter().cycle();
    group.bench_function(BenchmarkId::new("parameters", "valid"), |bencher| {
        counting::iter(bencher, || {
            parameter_cycle
                .next()
                .map(|parameters| black_box(parameters).validate(&validator))
        });
    });

    let invalid: Vec<Parameters> = (0..POOL_SIZE)
        .map(|seed| Parameters::new(seed, &format!("many-{seed}")))
        .collect();
    let ValidationError { errors } = invalid[0]
        .validate(&validator)
        .expect_err("a word is not an integer limit");
    assert_eq!(errors.len(), 1, "unexpected errors: {errors:?}");
    assert_eq!(errors[0].error_type, "int_parsing");
    assert_eq!(errors[0].loc, ["query", "limit"]);
    let mut parameter_cycle = invalid.iter().cycle();
    group.bench_function(BenchmarkId::new("parameters", "invalid"), |bencher| {
        counting::iter(bencher, || {
            parameter_cycle
                .next()
                .map(|parameters| black_box(parameters).validate(&validator))
        });
    });
}

fn bench_compile(group: &mut BenchmarkGroup<'_, WallTime>) {
    let validator = SchemaValidator::new(order_schema(0)).expect("the order schema compiles");
    assert_rejects_last_quantity(&validator, &invalid_order(0, 1));
    let mut title = 0;
    group.bench_function(BenchmarkId::new("compile", "body_schema"), |bencher| {
        counting::iter_batched(
            bencher,
            || {
                title += 1;
                order_schema(title)
            },
            SchemaValidator::new,
        );
    });

    let validator = ParameterValidator::new(parameter_schema(0)).expect("the parameter schema compiles");
    assert_accepts_parameters(&validator, 1);
    group.bench_function(BenchmarkId::new("compile", "parameter_schema"), |bencher| {
        counting::iter_batched(
            bencher,
            || {
                title += 1;
                parameter_schema(title)
            },
            ParameterValidator::new,
        );
    });
}

pub fn benches(criterion: &mut Criterion) {
    let mut group = criterion.benchmark_group("validate");
    bench_bodies(&mut group);
    bench_parameters(&mut group);
    bench_compile(&mut group);
    group.finish();
}
