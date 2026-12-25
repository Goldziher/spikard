//! An order-preserving document tree and a cursor that knows its JSON Pointer.
//!
//! `serde_json::Value` sorts object keys unless its `preserve_order` feature is on, and that feature
//! would apply to every crate in the build. [`Node`] keeps the document order on its own, and rejects
//! duplicate keys instead of keeping the last one.

use std::collections::BTreeMap;
use std::fmt;

use indexmap::IndexMap;
use indexmap::map::Entry;
use serde::de::{Deserialize, Deserializer, Error as _, MapAccess, SeqAccess, Visitor};
use serde_json::{Number, Value};

use crate::error::{CodegenError, Result};

/// A JSON or YAML value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Node {
    Null,
    Bool(bool),
    Number(Number),
    String(String),
    Array(Vec<Self>),
    Object(IndexMap<String, Self>),
}

impl Node {
    /// Parse JSON, or YAML 1.2 when `text` is not a JSON object.
    pub(super) fn parse(text: &str) -> Result<Self> {
        let json_error: Option<Box<dyn std::error::Error + Send + Sync>> = if text.trim_start().starts_with('{') {
            match serde_json::from_str(text) {
                Ok(node) => return Ok(node),
                Err(error) => Some(error.into()),
            }
        } else {
            None
        };
        // OpenAPI requires YAML 1.2, where `on` and `no` are strings.
        let options = serde_saphyr::options! { strict_booleans: true };
        match serde_saphyr::from_str_with_options(text, options) {
            Ok(node) => Ok(node),
            Err(yaml_error) => Err(CodegenError::SpecSyntax(
                json_error.unwrap_or_else(|| yaml_error.into()),
            )),
        }
    }

    /// Convert to a [`Value`], with the keys sorted whether or not `serde_json` preserves order.
    pub(super) fn to_value(&self) -> Value {
        match self {
            Self::Null => Value::Null,
            Self::Bool(value) => Value::Bool(*value),
            Self::Number(value) => Value::Number(value.clone()),
            Self::String(value) => Value::String(value.clone()),
            Self::Array(items) => Value::Array(items.iter().map(Self::to_value).collect()),
            Self::Object(entries) => {
                let sorted: BTreeMap<_, _> = entries
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_value()))
                    .collect();
                Value::Object(sorted.into_iter().collect())
            }
        }
    }

    const fn kind(&self) -> &'static str {
        match self {
            Self::Null => "null",
            Self::Bool(_) => "a boolean",
            Self::Number(_) => "a number",
            Self::String(_) => "a string",
            Self::Array(_) => "an array",
            Self::Object(_) => "an object",
        }
    }
}

impl<'de> Deserialize<'de> for Node {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        deserializer.deserialize_any(NodeVisitor)
    }
}

struct NodeVisitor;

impl<'de> Visitor<'de> for NodeVisitor {
    type Value = Node;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("a JSON or YAML value")
    }

    fn visit_unit<E>(self) -> std::result::Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_none<E>(self) -> std::result::Result<Node, E> {
        Ok(Node::Null)
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> std::result::Result<Node, D::Error> {
        Node::deserialize(deserializer)
    }

    fn visit_bool<E>(self, value: bool) -> std::result::Result<Node, E> {
        Ok(Node::Bool(value))
    }

    fn visit_i64<E>(self, value: i64) -> std::result::Result<Node, E> {
        Ok(Node::Number(value.into()))
    }

    fn visit_u64<E>(self, value: u64) -> std::result::Result<Node, E> {
        Ok(Node::Number(value.into()))
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> std::result::Result<Node, E> {
        Number::from_f64(value)
            .map(Node::Number)
            .ok_or_else(|| E::custom("a number must be finite"))
    }

    fn visit_str<E>(self, value: &str) -> std::result::Result<Node, E> {
        Ok(Node::String(value.to_owned()))
    }

    fn visit_string<E>(self, value: String) -> std::result::Result<Node, E> {
        Ok(Node::String(value))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut access: A) -> std::result::Result<Node, A::Error> {
        let mut items = Vec::new();
        while let Some(item) = access.next_element()? {
            items.push(item);
        }
        Ok(Node::Array(items))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut access: A) -> std::result::Result<Node, A::Error> {
        let mut entries = IndexMap::new();
        while let Some((key, value)) = access.next_entry::<String, Node>()? {
            match entries.entry(key) {
                Entry::Occupied(entry) => {
                    return Err(A::Error::custom(format!("duplicate key `{}`", entry.key())));
                }
                Entry::Vacant(entry) => {
                    entry.insert(value);
                }
            }
        }
        Ok(Node::Object(entries))
    }
}

/// A node and where it is. Typed accessors fail with the JSON Pointer of the offending value.
#[derive(Debug, Clone)]
pub(super) struct At<'a> {
    pub(super) node: &'a Node,
    pub(super) pointer: String,
}

impl<'a> At<'a> {
    pub(super) const fn root(node: &'a Node) -> Self {
        Self {
            node,
            pointer: String::new(),
        }
    }

    /// The member `key`, or `None` when it is absent or this is not an object.
    pub(super) fn get(&self, key: &str) -> Option<Self> {
        match self.node {
            Node::Object(entries) => entries.get(key).map(|node| self.child(key, node)),
            _ => None,
        }
    }

    pub(super) fn has(&self, key: &str) -> bool {
        matches!(self.node, Node::Object(entries) if entries.contains_key(key))
    }

    /// The first of `keys` that is present.
    pub(super) fn first_of<'k>(&self, keys: &[&'k str]) -> Option<&'k str> {
        keys.iter().copied().find(|key| self.has(key))
    }

    pub(super) fn required(&self, key: &str) -> Result<Self> {
        self.get(key)
            .ok_or_else(|| self.invalid(format!("missing required key `{key}`")))
    }

    /// The members of an object, in document order.
    pub(super) fn entries(&self) -> Result<Vec<(&'a str, Self)>> {
        match self.node {
            Node::Object(entries) => Ok(entries
                .iter()
                .map(|(key, node)| (key.as_str(), self.child(key, node)))
                .collect()),
            _ => Err(self.expected("an object")),
        }
    }

    /// The members of the object at `key`; none when it is absent.
    pub(super) fn entries_of(&self, key: &str) -> Result<Vec<(&'a str, Self)>> {
        self.get(key).map_or_else(|| Ok(Vec::new()), |at| at.entries())
    }

    pub(super) fn expect_object(&self) -> Result<()> {
        match self.node {
            Node::Object(_) => Ok(()),
            _ => Err(self.expected("an object")),
        }
    }

    pub(super) fn items(&self) -> Result<Vec<Self>> {
        match self.node {
            Node::Array(items) => Ok(items
                .iter()
                .enumerate()
                .map(|(index, node)| self.child(&index.to_string(), node))
                .collect()),
            _ => Err(self.expected("an array")),
        }
    }

    /// The items of the array at `key`; none when it is absent.
    pub(super) fn items_of(&self, key: &str) -> Result<Vec<Self>> {
        self.get(key).map_or_else(|| Ok(Vec::new()), |at| at.items())
    }

    pub(super) fn string(&self) -> Result<&'a str> {
        match self.node {
            Node::String(value) => Ok(value),
            _ => Err(self.expected("a string")),
        }
    }

    pub(super) fn opt_string(&self, key: &str) -> Result<Option<String>> {
        self.get(key).map(|at| at.string().map(str::to_owned)).transpose()
    }

    pub(super) fn required_string(&self, key: &str) -> Result<String> {
        self.required(key)?.string().map(str::to_owned)
    }

    pub(super) fn strings_of(&self, key: &str) -> Result<Vec<String>> {
        self.items_of(key)?
            .iter()
            .map(|at| at.string().map(str::to_owned))
            .collect()
    }

    pub(super) fn opt_bool(&self, key: &str) -> Result<Option<bool>> {
        self.get(key)
            .map(|at| match at.node {
                Node::Bool(value) => Ok(*value),
                _ => Err(at.expected("a boolean")),
            })
            .transpose()
    }

    /// The boolean at `key`, or `false` when it is absent.
    pub(super) fn flag(&self, key: &str) -> Result<bool> {
        Ok(self.opt_bool(key)?.unwrap_or_default())
    }

    pub(super) fn opt_number(&self, key: &str) -> Result<Option<Number>> {
        self.get(key)
            .map(|at| match at.node {
                Node::Number(value) => Ok(value.clone()),
                _ => Err(at.expected("a number")),
            })
            .transpose()
    }

    pub(super) fn opt_count(&self, key: &str) -> Result<Option<u64>> {
        self.get(key)
            .map(|at| match at.node {
                Node::Number(value) => value
                    .as_u64()
                    .ok_or_else(|| at.invalid("expected a non-negative integer")),
                _ => Err(at.expected("a non-negative integer")),
            })
            .transpose()
    }

    pub(super) fn invalid(&self, message: impl Into<String>) -> CodegenError {
        CodegenError::InvalidSpec {
            pointer: self.pointer.clone(),
            message: message.into(),
        }
    }

    pub(super) fn expected(&self, what: &str) -> CodegenError {
        self.invalid(format!("expected {what}, found {}", self.node.kind()))
    }

    /// Follow a JSON Pointer in URI fragment form, such as `/paths/~1users~1%7Bid%7D`.
    pub(super) fn follow(&self, fragment: &str) -> Option<Self> {
        let decoded = percent_decode(fragment)?;
        if decoded.is_empty() {
            return Some(self.clone());
        }
        decoded
            .strip_prefix('/')?
            .split('/')
            .try_fold(self.clone(), |at, token| at.step(&unescape_token(token)))
    }

    fn step(&self, token: &str) -> Option<Self> {
        match self.node {
            Node::Array(items) => {
                let node = items.get(token.parse::<usize>().ok()?)?;
                Some(self.child(token, node))
            }
            _ => self.get(token),
        }
    }

    fn child(&self, token: &str, node: &'a Node) -> Self {
        Self {
            node,
            pointer: format!("{}/{}", self.pointer, escape_token(token)),
        }
    }
}

/// Escape one reference token of a JSON Pointer.
pub(super) fn escape_token(token: &str) -> String {
    token.replace('~', "~0").replace('/', "~1")
}

/// Undo [`escape_token`].
pub(super) fn unescape_token(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}

fn percent_decode(text: &str) -> Option<String> {
    let mut decoded = Vec::with_capacity(text.len());
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = char::from(bytes.next()?).to_digit(16)?;
            let low = char::from(bytes.next()?).to_digit(16)?;
            decoded.push(u8::try_from(high * 16 + low).ok()?);
        } else {
            decoded.push(byte);
        }
    }
    String::from_utf8(decoded).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_and_yaml_keep_document_order() {
        for text in [r#"{"b": 1, "a": {"d": 2, "c": 3}}"#, "b: 1\na:\n  d: 2\n  c: 3\n"] {
            let node = Node::parse(text).unwrap();
            let root = At::root(&node);
            let keys: Vec<_> = root.entries().unwrap().into_iter().map(|(key, _)| key).collect();
            assert_eq!(keys, ["b", "a"]);
            let nested: Vec<_> = root.entries_of("a").unwrap().into_iter().map(|(key, _)| key).collect();
            assert_eq!(nested, ["d", "c"]);
        }
    }

    #[test]
    fn duplicate_keys_are_rejected() {
        for text in [r#"{"a": 1, "a": 2}"#, "a: 1\na: 2\n"] {
            assert!(matches!(Node::parse(text), Err(CodegenError::SpecSyntax(_))), "{text}");
        }
    }

    #[test]
    fn yaml_uses_version_1_2_booleans_and_string_keys() {
        let node = Node::parse("200: {answer: no, sure: true}\n").unwrap();
        let entry = At::root(&node).get("200").unwrap();
        assert_eq!(entry.opt_string("answer").unwrap().as_deref(), Some("no"));
        assert_eq!(entry.opt_bool("sure").unwrap(), Some(true));
    }

    #[test]
    fn follow_decodes_percent_and_pointer_escapes() {
        let node = Node::parse(r#"{"paths": {"/users/{id}": [{"a~b": 1}]}}"#).unwrap();
        let target = At::root(&node).follow("/paths/~1users~1%7Bid%7D/0/a~0b").unwrap();
        assert_eq!(target.node, &Node::Number(1.into()));
        assert_eq!(target.pointer, "/paths/~1users~1{id}/0/a~0b");
        assert!(At::root(&node).follow("/paths/missing").is_none());
    }

    #[test]
    fn accessors_report_the_pointer_of_a_wrong_type() {
        let node = Node::parse(r#"{"info": {"title": 1}}"#).unwrap();
        let error = At::root(&node)
            .get("info")
            .unwrap()
            .required_string("title")
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "Invalid spec at #/info/title: expected a string, found a number"
        );
    }
}
