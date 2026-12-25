//! Validating a valid body must not copy it. The allocation counter covers the process, so this binary
//! holds one test.

#[path = "common/counting_allocator.rs"]
mod counting_allocator;

use counting_allocator::measure;
use serde_json::{Value, json};
use spikard_core::SchemaValidator;
use std::hint::black_box;

const INSTANCE_BYTES: usize = 100 * 1_024;

fn order_schema() -> Value {
    json!({
        "type": "object",
        "required": ["id", "items"],
        "properties": {
            "id": { "type": "integer", "minimum": 0 },
            "items": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "required": ["sku", "quantity"],
                    "properties": {
                        "sku": { "type": "string", "pattern": "^SKU-[0-9]{8}$" },
                        "quantity": { "type": "integer", "minimum": 1 },
                        "note": { "type": "string", "maxLength": 200 }
                    }
                }
            }
        }
    })
}

/// An order that serializes to at least `INSTANCE_BYTES`.
fn order() -> Value {
    let item = |index: usize| json!({ "sku": format!("SKU-{index:08}"), "quantity": 1, "note": "Leave at the desk" });
    let item_count = INSTANCE_BYTES / item(0).to_string().len() + 1;
    json!({ "id": 1, "items": (0..item_count).map(item).collect::<Vec<_>>() })
}

#[test]
fn validating_a_valid_body_does_not_copy_it() {
    let validator = SchemaValidator::new(order_schema()).expect("the order schema compiles");
    let order = order();
    assert!(order.to_string().len() >= INSTANCE_BYTES);
    // The regex engine allocates its cache on first use. ~keep
    validator.validate(&order).expect("the order matches the schema");

    let (_, copying) = measure(|| black_box(order.clone()));
    let (result, validating) = measure(|| validator.validate(black_box(&order)));

    result.expect("the order matches the schema");
    assert!(
        copying.bytes >= INSTANCE_BYTES as u64,
        "the counter missed the copy it is compared with: {copying:?}"
    );
    assert!(
        validating.bytes < copying.bytes / 100 && validating.count < copying.count / 100,
        "validation allocated {validating:?}; a copy of the instance takes {copying:?}"
    );
}
