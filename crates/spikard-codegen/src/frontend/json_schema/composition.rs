//! `allOf`, `oneOf` and `anyOf`, and the merge of inherited fields.

use std::collections::HashSet;

use super::{Body, Dialect, SchemaLowering, require_field};
use crate::error::{CodegenError, Result};
use crate::frontend::diagnostic::DiagnosticKind;
use crate::frontend::document::{At, Node};
use crate::ir::{
    AdditionalProperties, Discriminator, DiscriminatorMapping, EnumBase, Facets, Field, Schema, Shape, Type,
    UnionMatching,
};

/// Keywords that make an `allOf` member or a union variant more than an annotation.
const STRUCTURAL: &[&str] = &[
    "$ref",
    "additionalProperties",
    "allOf",
    "anyOf",
    "const",
    "enum",
    "items",
    "oneOf",
    "properties",
    "required",
    "type",
];

/// Keywords that describe an object's members.
const MEMBERS: &[&str] = &["additionalProperties", "properties", "required"];

/// Keywords an `allOf` member may not have if its fields are to be merged in place.
const NOT_MERGEABLE: &[&str] = &["$ref", "allOf", "anyOf", "const", "enum", "items", "oneOf"];

/// One part of an `allOf` that is merged once every type is known.
pub(super) enum Member {
    /// A named type whose fields are inherited.
    Parent { name: String, pointer: String },
    /// Fields written in place.
    Own {
        fields: Vec<Field>,
        required: Vec<String>,
        additional_properties: AdditionalProperties,
        pointer: String,
    },
}

impl<'a> SchemaLowering<'a> {
    /// Lower `allOf`. `None` means its members only annotate and the rest of the schema decides.
    pub(super) fn all_of(&mut self, at: &At<'a>, name: &str, facets: &mut Facets) -> Result<Option<Body>> {
        let mut structural = Vec::new();
        for member in at.required("allOf")?.items()? {
            if member.first_of(STRUCTURAL).is_some() || member.node == &Node::Bool(false) {
                structural.push(member);
            } else if member.node != &Node::Bool(true) {
                self.check_keywords(&member);
                facets.absorb(self.facets(&member)?);
            }
        }
        if structural.is_empty() {
            return Ok(None);
        }
        self.report_left_out(at, &["oneOf", "anyOf", "items", "discriminator"], "next to `allOf`");
        let has_own_members = at.first_of(MEMBERS).is_some();
        match structural.as_slice() {
            [only] if !has_own_members => self.body(only, name, facets).map(Some),
            members => self.compose(at, name, members, facets).map(Some),
        }
    }

    fn compose(&mut self, at: &At<'a>, name: &str, structural: &[At<'a>], facets: &mut Facets) -> Result<Body> {
        let mut members = Vec::with_capacity(structural.len() + 1);
        for (index, member) in structural.iter().enumerate() {
            if member.first_of(NOT_MERGEABLE).is_none() && matches!(member.node, Node::Object(_)) {
                if let Some(declared) = member.get("type")
                    && declared.node != &Node::String("object".to_owned())
                {
                    self.not_an_object(&member.pointer);
                    continue;
                }
                self.check_keywords(member);
                facets.absorb(self.facets(member)?);
                members.push(self.own_member(member, name)?);
                continue;
            }
            let schema = self.lower(member, &format!("{name}Part{}", index + 1))?;
            facets.absorb(schema.facets);
            match schema.ty {
                Type::Named { name } => members.push(Member::Parent {
                    name,
                    pointer: member.pointer.clone(),
                }),
                _ => self.not_an_object(&member.pointer),
            }
        }
        if at.first_of(MEMBERS).is_some() {
            members.push(self.own_member(at, name)?);
        }
        self.pending.insert(name.to_owned(), members);
        Ok(Body::Define(Shape::Struct {
            fields: Vec::new(),
            additional_properties: AdditionalProperties::Unspecified,
            parents: Vec::new(),
        }))
    }

    fn own_member(&mut self, at: &At<'a>, name: &str) -> Result<Member> {
        Ok(Member::Own {
            fields: self.fields(at, name)?,
            required: at.strings_of("required")?,
            additional_properties: self.additional_properties(at, name)?,
            pointer: at.pointer.clone(),
        })
    }

    fn not_an_object(&mut self, pointer: &str) {
        self.unsupported(
            pointer,
            "an `allOf` member that is not an object was left out of the merged type",
        );
    }

    /// Lower `oneOf` or `anyOf`. `None` means it only constrains the members declared beside it.
    pub(super) fn union(&mut self, at: &At<'a>, key: &str, name: &str, facets: &mut Facets) -> Result<Option<Body>> {
        let list = at.required(key)?;
        if at.first_of(MEMBERS).is_some() || at.has("items") {
            self.unsupported(
                &list.pointer,
                format!("`{key}` next to `properties` or `items` was left out"),
            );
            return Ok(None);
        }
        if key == "oneOf" {
            self.report_left_out(at, &["anyOf"], "next to `oneOf`");
        }
        let mut variants = list.items()?;
        if variants.is_empty() {
            return Err(list.invalid(format!("`{key}` must not be empty")));
        }
        let total = variants.len();
        for variant in variants.iter().filter(|variant| is_null(variant)) {
            self.check_null_variant(variant);
        }
        variants.retain(|variant| !is_null(variant));
        if variants.is_empty() {
            return Ok(Some(Body::Inline(Type::Null)));
        }
        facets.nullable |= variants.len() < total;
        let inherited = self.declared_types(at, facets)?;
        if let [only] = variants.as_slice() {
            if only.first_of(STRUCTURAL).is_some() || inherited.is_empty() {
                return self.body(only, name, facets).map(Some);
            }
            // The variant only refines the type declared beside it.
            self.check_keywords(only);
            facets.absorb(self.facets(only)?);
            if let [declared] = inherited.as_slice() {
                return self.typed(only, declared, name).map(Some);
            }
            return Ok(None);
        }
        if inherited.len() > 1 && variants.iter().any(|variant| variant.first_of(STRUCTURAL).is_none()) {
            self.report_left_out(
                at,
                &["type"],
                &format!("next to `{key}` variants without a type of their own"),
            );
        }
        let mut lowered = Vec::with_capacity(variants.len());
        for (index, variant) in variants.iter().enumerate() {
            let hint = format!("{name}Variant{}", index + 1);
            lowered.push(match inherited.as_slice() {
                [declared] if variant.first_of(STRUCTURAL).is_none() && matches!(variant.node, Node::Object(_)) => {
                    self.inheriting_variant(variant, declared, &hint)?
                }
                _ => self.lower(variant, &hint)?,
            });
        }
        let discriminator = self.discriminator(at, &lowered)?;
        Ok(Some(Body::Define(Shape::Union {
            matching: if key == "oneOf" {
                UnionMatching::One
            } else {
                UnionMatching::Any
            },
            variants: lowered,
            discriminator,
        })))
    }

    /// Report a null variant spelled in a way `OpenAPI` 3.0 does not have.
    fn check_null_variant(&mut self, at: &At<'a>) {
        for key in ["type", "const"] {
            if let Some(member) = at.get(key) {
                self.expect_dialect(&member, Dialect::OpenApi31, "a variant that is only `null`");
            }
        }
    }

    /// A variant without a type of its own, such as `{format: ipv4}`, beside a shared `type`.
    fn inheriting_variant(&mut self, at: &At<'a>, declared: &str, hint: &str) -> Result<Schema> {
        self.check_keywords(at);
        let facets = self.facets(at)?;
        let name = self.names.claim(hint);
        let body = self.typed(at, declared, &name)?;
        Ok(Schema {
            ty: self.hoist(body, &name, &at.pointer),
            facets,
        })
    }

    fn discriminator(&mut self, at: &At<'a>, variants: &[Schema]) -> Result<Option<Discriminator>> {
        let Some(declared) = at.get("discriminator") else {
            return Ok(None);
        };
        self.report_keys_except(&declared, &[&["propertyName", "mapping"]], "discriminator key");
        let mut mapping = Vec::new();
        for (value, target) in declared.entries_of("mapping")? {
            let type_name = self.mapping_target(target.string()?);
            if let Some(type_name) = type_name
                && variants
                    .iter()
                    .any(|variant| variant.type_name() == Some(type_name.as_str()))
            {
                mapping.push(DiscriminatorMapping {
                    value: value.to_owned(),
                    type_name,
                });
            } else {
                self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    target.pointer,
                    "a discriminator mapping to a schema that is not a variant was left out",
                );
            }
        }
        for (index, variant) in variants.iter().enumerate() {
            match variant.type_name() {
                Some(name) if mapping.iter().any(|entry| entry.type_name == name) => {}
                Some(name) if self.is_component(name) => mapping.push(DiscriminatorMapping {
                    value: name.to_owned(),
                    type_name: name.to_owned(),
                }),
                _ => self.unsupported(
                    &declared.pointer,
                    format!(
                        "variant {} has no name, so no discriminator value selects it",
                        index + 1
                    ),
                ),
            }
        }
        Ok(Some(Discriminator {
            property: declared.required_string("propertyName")?,
            mapping,
        }))
    }

    /// A mapping value is a reference or a bare component name.
    fn mapping_target(&self, target: &str) -> Option<String> {
        target.strip_prefix('#').map_or_else(
            || self.is_component(target).then(|| target.to_owned()),
            |fragment| {
                let resolved = self.root.follow(fragment)?;
                self.component_name(&resolved.pointer)
            },
        )
    }

    fn is_component(&self, name: &str) -> bool {
        self.root
            .follow(self.prefix.trim_end_matches('/'))
            .is_some_and(|components| components.has(name))
    }

    /// Fill in the structs that `allOf` composed.
    pub(super) fn merge_pending(&mut self) -> Result<()> {
        let names: Vec<_> = self.pending.keys().cloned().collect();
        for name in names {
            self.merge(&name, &mut Vec::new())?;
        }
        Ok(())
    }

    fn merge(&mut self, name: &str, active: &mut Vec<String>) -> Result<()> {
        if active.iter().any(|other| other == name) {
            return Err(self.cycle(name, "`allOf` inherits from itself"));
        }
        let Some(members) = self.pending.shift_remove(name) else {
            return Ok(());
        };
        active.push(name.to_owned());
        let mut merged = Merged::default();
        for member in members {
            match member {
                Member::Own {
                    fields,
                    required,
                    additional_properties,
                    pointer,
                } => {
                    self.merge_fields(&mut merged, fields, &pointer);
                    merged.required.extend(required);
                    merged.restrict(additional_properties);
                }
                Member::Parent { name: parent, pointer } => {
                    self.merge_parent(&mut merged, parent, &pointer, active)?;
                }
            }
        }
        active.pop();
        for required in &merged.required {
            require_field(&mut merged.fields, required);
        }
        if let Some(definition) = self.types.get_mut(name) {
            definition.shape = Shape::Struct {
                fields: merged.fields,
                additional_properties: merged.additional_properties,
                parents: merged.parents,
            };
        }
        Ok(())
    }

    fn merge_parent(
        &mut self,
        merged: &mut Merged,
        parent: String,
        pointer: &str,
        active: &mut Vec<String>,
    ) -> Result<()> {
        let target = self.resolve_alias(&parent)?;
        self.merge(&target, active)?;
        let shape = self.types.get(&target).map(|definition| definition.shape.clone());
        if let Some(Shape::Struct {
            fields,
            additional_properties,
            ..
        }) = shape
        {
            self.merge_fields(merged, fields, pointer);
            merged.restrict(additional_properties);
            merged.parents.push(parent);
        } else if !matches!(
            shape,
            Some(Shape::Alias {
                target: Type::Map { .. } | Type::Any
            })
        ) {
            self.not_an_object(pointer);
        }
        Ok(())
    }

    /// Add `fields`, letting a later declaration refine an earlier one of the same name.
    fn merge_fields(&mut self, merged: &mut Merged, fields: Vec<Field>, pointer: &str) {
        for mut field in fields {
            let Some(existing) = merged.fields.iter_mut().find(|existing| existing.name == field.name) else {
                merged.fields.push(field);
                continue;
            };
            if existing.schema.ty != field.schema.ty && !self.narrows(&existing.schema.ty, &field.schema.ty) {
                self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    pointer,
                    format!(
                        "`allOf` declares the property `{}` with different types; the last one was used",
                        field.name
                    ),
                );
            }
            field.required |= existing.required;
            let inherited = std::mem::take(&mut existing.schema.facets);
            // Both schemas apply, so `null` needs the consent of both.
            let nullable = field.schema.facets.nullable && inherited.nullable;
            field.schema.facets.absorb(inherited);
            field.schema.facets.nullable = nullable;
            *existing = field;
        }
    }

    /// Whether every value of `narrow` is evidently a value of `wide`.
    fn narrows(&self, wide: &Type, narrow: &Type) -> bool {
        match (wide, narrow) {
            (Type::Any, _) | (Type::String { format: None }, Type::String { .. }) => true,
            (Type::String { format: None }, Type::Literal { value }) => value.is_string(),
            (Type::String { format: None }, Type::Named { name }) => matches!(
                self.types.get(name).map(|definition| &definition.shape),
                Some(Shape::Enum {
                    base: EnumBase::String,
                    ..
                })
            ),
            _ => false,
        }
    }

    /// Follow aliases from `name` to the type that defines a shape.
    fn resolve_alias(&self, name: &str) -> Result<String> {
        let mut current = name;
        let mut seen = HashSet::new();
        while seen.insert(current) {
            match self.types.get(current).map(|definition| &definition.shape) {
                Some(Shape::Alias {
                    target: Type::Named { name },
                }) => current = name,
                _ => return Ok(current.to_owned()),
            }
        }
        Err(self.cycle(name, "the schema refers only to itself"))
    }

    fn cycle(&self, name: &str, message: &str) -> CodegenError {
        CodegenError::InvalidSpec {
            pointer: self
                .types
                .get(name)
                .map_or_else(String::new, |definition| definition.pointer.clone()),
            message: message.to_owned(),
        }
    }

    /// Every alias must lead to a shape.
    pub(super) fn check_aliases(&self) -> Result<()> {
        self.types
            .keys()
            .try_for_each(|name| self.resolve_alias(name).map(drop))
    }
}

/// The struct an `allOf` is building.
#[derive(Default)]
struct Merged {
    fields: Vec<Field>,
    required: Vec<String>,
    additional_properties: AdditionalProperties,
    parents: Vec<String>,
}

impl Merged {
    /// Combine two policies, keeping the stricter one.
    fn restrict(&mut self, other: AdditionalProperties) {
        if strictness(&other) > strictness(&self.additional_properties) {
            self.additional_properties = other;
        }
    }
}

const fn strictness(policy: &AdditionalProperties) -> u8 {
    match policy {
        AdditionalProperties::Unspecified => 0,
        AdditionalProperties::Allowed => 1,
        AdditionalProperties::Typed { .. } => 2,
        AdditionalProperties::Forbidden => 3,
    }
}

/// Whether a schema accepts only `null`.
fn is_null(at: &At<'_>) -> bool {
    let is = |key: &str, expected: &Node| at.get(key).is_some_and(|member| member.node == expected);
    is("type", &Node::String("null".to_owned()))
        || is("const", &Node::Null)
        || is("enum", &Node::Array(vec![Node::Null]))
}
