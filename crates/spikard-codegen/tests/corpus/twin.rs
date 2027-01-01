//! A corpus document with a plain word in place of every string that a generator copies.
//!
//! The generators must declare the same for both documents. A declaration that only the corpus
//! document gets has escaped from one of its strings. `spikard-codegen` and `spikard-cli` include
//! this file.

use serde_json::{Map, Value};
use std::collections::BTreeSet;

/// Equal strings get equal words. The words are in the order of the strings, so that both documents
/// are written in the same order.
pub fn twin(document: &Value) -> Value {
    let mut found = BTreeSet::new();
    root(&mut document.clone(), &mut |text| {
        found.insert(text.clone());
    });
    let found: Vec<String> = found.into_iter().collect();
    let mut plain = document.clone();
    root(&mut plain, &mut |text| {
        let rank = found.binary_search(text).expect("a collected string");
        *text = format!("n{rank:05}");
    });
    plain
}

type Replace<'a> = dyn FnMut(&mut String) + 'a;

fn object(value: &mut Value) -> &mut Map<String, Value> {
    value.as_object_mut().expect("an object")
}

fn list(value: &mut Value) -> &mut Vec<Value> {
    value.as_array_mut().expect("a list")
}

/// A member that is not in the list above it would keep its strings in both documents.
fn unknown(keyword: &str) -> ! {
    panic!("the corpus has `{keyword}`, which `twin.rs` does not know")
}

fn rename_keys(map: &mut Map<String, Value>, rename: &mut Replace<'_>) {
    *map = std::mem::take(map)
        .into_iter()
        .map(|(mut key, value)| {
            rename(&mut key);
            (key, value)
        })
        .collect();
}

/// Every string and key in a value that the document chooses freely.
fn free(value: &mut Value, replace: &mut Replace<'_>) {
    match value {
        Value::String(text) => replace(text),
        Value::Array(items) => items.iter_mut().for_each(|item| free(item, replace)),
        Value::Object(members) => {
            rename_keys(members, replace);
            members.values_mut().for_each(|member| free(member, replace));
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => {}
    }
}

fn root(document: &mut Value, replace: &mut Replace<'_>) {
    for (key, member) in object(document) {
        match key.as_str() {
            "openapi" => {}
            "info" => {
                for (key, text) in object(member) {
                    match key.as_str() {
                        "version" => {}
                        "title" | "description" => free(text, replace),
                        other => unknown(other),
                    }
                }
            }
            "tags" => list(member).iter_mut().for_each(|tag| free_members(tag, replace)),
            "paths" => paths(member, replace),
            "components" => {
                for (key, schemas) in object(member) {
                    match key.as_str() {
                        "schemas" => named_schemas(schemas, replace),
                        other => unknown(other),
                    }
                }
            }
            other => unknown(other),
        }
    }
}

/// The values of an object whose keys are fixed.
fn free_members(value: &mut Value, replace: &mut Replace<'_>) {
    object(value).values_mut().for_each(|member| free(member, replace));
}

fn paths(value: &mut Value, replace: &mut Replace<'_>) {
    let items = object(value);
    // The segments stay apart, because the PHP generator groups the routes by the first one.
    rename_keys(items, &mut |path| {
        let segments: Vec<String> = path
            .split('/')
            .map(|segment| {
                let mut segment = segment.to_owned();
                if !segment.is_empty() {
                    replace(&mut segment);
                }
                segment
            })
            .collect();
        *path = segments.join("/");
    });
    for item in items.values_mut() {
        for operation in object(item).values_mut() {
            for (key, member) in object(operation) {
                match key.as_str() {
                    "operationId" | "summary" | "description" => free(member, replace),
                    "parameters" => list(member).iter_mut().for_each(|entry| parameter(entry, replace)),
                    "responses" => object(member)
                        .values_mut()
                        .for_each(|response| free_members(response, replace)),
                    other => unknown(other),
                }
            }
        }
    }
}

fn parameter(value: &mut Value, replace: &mut Replace<'_>) {
    for (key, member) in object(value) {
        match key.as_str() {
            "in" => {}
            "name" | "description" => free(member, replace),
            "schema" => schema(member, replace),
            other => unknown(other),
        }
    }
}

fn named_schemas(value: &mut Value, replace: &mut Replace<'_>) {
    let schemas = object(value);
    rename_keys(schemas, replace);
    schemas.values_mut().for_each(|member| schema(member, replace));
}

fn schema(value: &mut Value, replace: &mut Replace<'_>) {
    for (key, member) in object(value) {
        match key.as_str() {
            "type" => {}
            "description" | "default" | "examples" | "enum" => free(member, replace),
            "properties" => named_schemas(member, replace),
            "items" | "additionalProperties" => schema(member, replace),
            other => unknown(other),
        }
    }
}
