//! Keywords that annotate or constrain a schema, and reports about the ones left out.

use super::{Dialect, SchemaLowering};
use crate::error::Result;
use crate::frontend::diagnostic::DiagnosticKind;
use crate::frontend::document::{At, Node};
use crate::ir::{Constraints, Docs, ExternalDocs, Facets};

/// Keywords that describe a position rather than a type; meaningful next to a `$ref`.
const POSITION_KEYWORDS: &[&str] = &[
    "default",
    "deprecated",
    "description",
    "example",
    "examples",
    "exclusiveMaximum",
    "exclusiveMinimum",
    "externalDocs",
    "maxItems",
    "maxLength",
    "maxProperties",
    "maximum",
    "minItems",
    "minLength",
    "minProperties",
    "minimum",
    "multipleOf",
    "nullable",
    "pattern",
    "readOnly",
    "title",
    "uniqueItems",
    "writeOnly",
];

/// Keywords that determine the type, besides `$ref`.
const TYPE_KEYWORDS: &[&str] = &[
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
    "contentEncoding",
    "contentMediaType",
    "discriminator",
    "enum",
    "format",
    "items",
    "oneOf",
    "properties",
    "required",
    "type",
];

/// Keywords that only organise the document: comments, and definitions reached through `$ref`.
const NEUTRAL_KEYWORDS: &[&str] = &["$comment", "$defs", "definitions"];

impl<'a> SchemaLowering<'a> {
    /// Report every keyword of `at` that lowering does not read.
    pub(super) fn check_keywords(&mut self, at: &At<'a>) {
        self.report_keys_except(
            at,
            &[POSITION_KEYWORDS, TYPE_KEYWORDS, NEUTRAL_KEYWORDS],
            "schema keyword",
        );
    }

    /// Report the siblings of a `$ref` that change its type, and all of them where they have no effect.
    pub(super) fn check_reference_siblings(&mut self, at: &At<'a>) {
        self.report_keys_except(
            at,
            &[&["$ref"], POSITION_KEYWORDS, NEUTRAL_KEYWORDS],
            "keyword next to `$ref`",
        );
        let message = match self.dialect {
            Dialect::OpenApi30 => "OpenAPI 3.0 ignores keywords next to `$ref`; they were applied as in 3.1",
            Dialect::AsyncApi30 => "AsyncAPI 3.0 ignores keywords next to `$ref`; they were applied anyway",
            Dialect::OpenApi31 => return,
        };
        if at.first_of(POSITION_KEYWORDS).is_some() {
            self.diagnostics
                .push(DiagnosticKind::VersionMismatch, at.pointer.clone(), message);
        }
    }

    /// Report every key of `at` that is in none of `known` and is not an extension.
    pub(in crate::frontend) fn report_keys_except(&mut self, at: &At<'a>, known: &[&[&str]], what: &str) {
        let Node::Object(entries) = at.node else {
            return;
        };
        for key in entries.keys() {
            if key.starts_with("x-") || known.iter().any(|keys| keys.contains(&key.as_str())) {
                continue;
            }
            if let Some(member) = at.get(key) {
                self.unsupported(&member.pointer, format!("unsupported {what} `{key}` was left out"));
            }
        }
    }

    /// Report `at` when the document's dialect does not have what `dialect` introduced.
    pub(in crate::frontend) fn expect_dialect(&mut self, at: &At<'a>, dialect: Dialect, what: &str) {
        // What `OpenAPI` 3.1 added to 3.0 is JSON Schema, which `AsyncAPI` has too.
        let known = self.dialect == dialect || (self.dialect, dialect) == (Dialect::AsyncApi30, Dialect::OpenApi31);
        if !known {
            let format = match dialect {
                Dialect::OpenApi30 => "OpenAPI 3.0",
                Dialect::OpenApi31 => "OpenAPI 3.1",
                Dialect::AsyncApi30 => "AsyncAPI 3.0",
            };
            self.diagnostics.push(
                DiagnosticKind::VersionMismatch,
                at.pointer.clone(),
                format!("{what} is only defined in {format}; it was applied anyway"),
            );
        }
    }

    pub(super) fn facets(&mut self, at: &At<'a>) -> Result<Facets> {
        if let Some(nullable) = at.get("nullable") {
            self.expect_dialect(&nullable, Dialect::OpenApi30, "`nullable`");
        }
        for key in ["const", "examples", "contentEncoding", "contentMediaType"] {
            if let Some(keyword) = at.get(key) {
                self.expect_dialect(&keyword, Dialect::OpenApi31, &format!("the schema keyword `{key}`"));
            }
        }
        let mut examples: Vec<_> = at
            .items_of("examples")?
            .iter()
            .map(|item| item.node.to_value())
            .collect();
        examples.extend(at.get("example").map(|example| example.node.to_value()));
        Ok(Facets {
            nullable: at.flag("nullable")?,
            read_only: at.flag("readOnly")?,
            write_only: at.flag("writeOnly")?,
            default: at.get("default").map(|default| default.node.to_value()),
            constraints: self.constraints(at)?,
            docs: Docs {
                title: at.opt_string("title")?,
                summary: None,
                description: at.opt_string("description")?,
                deprecated: at.flag("deprecated")?,
                examples,
                external_docs: self.external_docs(at)?,
            },
        })
    }

    pub(in crate::frontend) fn external_docs(&mut self, at: &At<'a>) -> Result<Option<ExternalDocs>> {
        let Some(docs) = at.get("externalDocs") else {
            return Ok(None);
        };
        self.report_keys_except(&docs, &[&["url", "description"]], "external documentation key");
        Ok(Some(ExternalDocs {
            url: docs.required_string("url")?,
            description: docs.opt_string("description")?,
        }))
    }

    fn constraints(&mut self, at: &At<'a>) -> Result<Constraints> {
        let mut constraints = Constraints {
            minimum: at.opt_number("minimum")?,
            maximum: at.opt_number("maximum")?,
            exclusive_minimum: None,
            exclusive_maximum: None,
            multiple_of: at.opt_number("multipleOf")?,
            min_length: at.opt_count("minLength")?,
            max_length: at.opt_count("maxLength")?,
            pattern: at.opt_string("pattern")?,
            min_items: at.opt_count("minItems")?,
            max_items: at.opt_count("maxItems")?,
            unique_items: at.flag("uniqueItems")?,
            min_properties: at.opt_count("minProperties")?,
            max_properties: at.opt_count("maxProperties")?,
        };
        if self.has_exclusive_flag(at, "exclusiveMinimum")? {
            constraints.exclusive_minimum = constraints.minimum.take();
        } else if !is_flag(at, "exclusiveMinimum") {
            constraints.exclusive_minimum = at.opt_number("exclusiveMinimum")?;
        }
        if self.has_exclusive_flag(at, "exclusiveMaximum")? {
            constraints.exclusive_maximum = constraints.maximum.take();
        } else if !is_flag(at, "exclusiveMaximum") {
            constraints.exclusive_maximum = at.opt_number("exclusiveMaximum")?;
        }
        Ok(constraints)
    }

    /// Whether `key` is the 3.0 form: `true`, making the inclusive bound exclusive.
    fn has_exclusive_flag(&mut self, at: &At<'a>, key: &str) -> Result<bool> {
        let Some(bound) = at.get(key) else {
            return Ok(false);
        };
        if is_flag(at, key) {
            self.expect_dialect(&bound, Dialect::OpenApi30, &format!("a boolean `{key}`"));
            at.flag(key)
        } else {
            self.expect_dialect(&bound, Dialect::OpenApi31, &format!("a numeric `{key}`"));
            Ok(false)
        }
    }

    /// `format`, or the format equivalent to `contentEncoding` and `contentMediaType`.
    pub(super) fn string_format(&mut self, at: &At<'a>) -> Result<Option<String>> {
        let format = at.opt_string("format")?;
        let encoding = at.opt_string("contentEncoding")?;
        let media_type = at.opt_string("contentMediaType")?;
        let derived = match (encoding.as_deref(), media_type.as_deref()) {
            (None, None) => return Ok(format),
            (Some("base64"), None | Some("application/octet-stream")) => Some("byte".to_owned()),
            (None, Some("application/octet-stream")) => Some("binary".to_owned()),
            _ => None,
        };
        if derived.is_none() || format.is_some() {
            self.unsupported(
                &at.pointer,
                "`contentEncoding` and `contentMediaType` were left out; only base64 and octet-stream are supported, without `format`",
            );
            return Ok(format);
        }
        Ok(derived)
    }
}

fn is_flag(at: &At<'_>, key: &str) -> bool {
    at.get(key).is_some_and(|bound| matches!(bound.node, Node::Bool(_)))
}
