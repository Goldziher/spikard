//! `allOf`, `oneOf` and `anyOf`, and the merge of inherited fields.

use std::collections::HashSet;

use serde_json::Value;

use super::{Body, Dialect, SchemaLowering, enum_base, require_field};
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

/// Keywords that refine a string or a number.
const FORMATS: &[&str] = &["format", "contentEncoding", "contentMediaType"];

/// Keywords an `allOf` member may not have if its fields are to be merged in place.
const NOT_MERGEABLE: &[&str] = &["$ref", "allOf", "anyOf", "const", "enum", "items", "oneOf"];

/// One part of an `allOf` that is merged once every type is known.
pub(super) enum Member {
    /// A named type. Its fields are inherited if it is an object.
    Parent { name: String, pointer: String },
    /// Fields written in place.
    Own {
        fields: Vec<Field>,
        required: Vec<String>,
        additional_properties: AdditionalProperties,
        pointer: String,
    },
    /// A type without a name that is not an object with fields. Its other facets are merged already.
    Value { ty: Type, nullable: bool, pointer: String },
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
                self.report_left_out(
                    &member,
                    &["format", "contentEncoding", "contentMediaType", "discriminator"],
                    "in an `allOf` member without a `type`",
                );
                let annotations = self.facets(&member)?;
                self.absorb(facets, annotations, &member.pointer);
            }
        }
        if structural.is_empty() {
            return Ok(None);
        }
        self.report_left_out(
            at,
            &[
                "oneOf",
                "anyOf",
                "items",
                "discriminator",
                "format",
                "contentEncoding",
                "contentMediaType",
            ],
            "next to `allOf`",
        );
        let has_own_members = at.first_of(MEMBERS).is_some();
        match structural.as_slice() {
            [only] if !has_own_members => self.body(only, name, facets).map(Some),
            members => self.compose(at, name, members, facets).map(Some),
        }
    }

    fn compose(&mut self, at: &At<'a>, name: &str, structural: &[At<'a>], facets: &mut Facets) -> Result<Body> {
        let has_own_members = at.first_of(MEMBERS).is_some();
        let mut members = Vec::with_capacity(structural.len() + 1);
        // Every member applies, so `null` needs the consent of all of them.
        let mut nullable = !has_own_members;
        for (index, member) in structural.iter().enumerate() {
            let is_object = member
                .get("type")
                .is_none_or(|declared| declared.node == &Node::String("object".to_owned()));
            let mut declared =
                if is_object && member.first_of(NOT_MERGEABLE).is_none() && matches!(member.node, Node::Object(_)) {
                    self.check_keywords(member);
                    self.check_format(member, &["object"]);
                    self.report_left_out(member, &["discriminator"], "in an `allOf` member");
                    members.push(self.own_member(member, name)?);
                    self.facets(member)?
                } else {
                    let Schema { ty, facets } = self.lower(member, &format!("{name}Part{}", index + 1))?;
                    let pointer = member.pointer.clone();
                    members.push(match ty {
                        Type::Named { name } => Member::Parent { name, pointer },
                        ty => Member::Value {
                            ty,
                            nullable: facets.nullable,
                            pointer,
                        },
                    });
                    facets
                };
            nullable &= std::mem::take(&mut declared.nullable);
            self.absorb(facets, declared, &member.pointer);
        }
        facets.nullable |= nullable;
        if has_own_members {
            members.push(self.own_member(at, name)?);
        }
        if members
            .iter()
            .all(|member| matches!(member, Member::Value { ty, .. } if !matches!(ty, Type::Map { .. })))
        {
            let common = self.common_type(members);
            self.absorb(facets, common.facets, &at.pointer);
            return Ok(Body::Inline(common.ty));
        }
        self.pending.insert(name.to_owned(), members);
        Ok(Body::Define(Shape::Struct {
            fields: Vec::new(),
            additional_properties: AdditionalProperties::Unspecified,
            parents: Vec::new(),
        }))
    }

    /// The type of an `allOf` without objects: the narrowest of its members, which all apply.
    fn common_type(&mut self, members: Vec<Member>) -> Schema {
        let mut common = Schema::new(Type::Any);
        for member in members {
            let (schema, pointer) = match member {
                Member::Parent { name, pointer } => (Schema::new(Type::Named { name }), pointer),
                Member::Value { ty, nullable, pointer } => {
                    let mut schema = Schema::new(ty);
                    schema.facets.nullable = nullable;
                    (schema, pointer)
                }
                Member::Own { .. } => continue,
            };
            let (combined, agree) = self.intersect(common, schema, &pointer);
            if !agree {
                self.unsupported(
                    &pointer,
                    "an `allOf` member that has no type in common with the others; the type was widened to any value",
                );
                return Schema::new(Type::Any);
            }
            common = combined;
        }
        common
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
        if key == "oneOf" {
            self.report_left_out(at, &["anyOf"], "next to `oneOf`");
        }
        if at.first_of(MEMBERS).is_some() || at.has("items") {
            self.report_left_out(at, &[key, "discriminator"], "next to `properties` or `items`");
            return Ok(None);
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
        if variants.len() < 2 {
            self.report_left_out(at, &["discriminator"], "with a single variant");
        }
        if variants.is_empty() {
            return Ok(Some(Body::Inline(Type::Null)));
        }
        facets.nullable |= variants.len() < total;
        let inherited = self.declared_types(at, facets)?;
        if let [only] = variants.as_slice() {
            if only.first_of(STRUCTURAL).is_some() || inherited.is_empty() {
                self.report_left_out(at, FORMATS, &format!("next to `{key}`"));
                return self.body(only, name, facets).map(Some);
            }
            // The variant only refines the type declared beside it.
            self.check_keywords(only);
            let refinement = self.facets(only)?;
            self.absorb(facets, refinement, &only.pointer);
            if let [declared] = inherited.as_slice() {
                self.report_left_out(at, FORMATS, &format!("next to `{key}`"));
                self.check_format(only, &inherited);
                return self.typed(only, declared, name).map(Some);
            }
            self.report_left_out(only, FORMATS, "in a variant without a single `type`");
            return Ok(None);
        }
        self.report_left_out(at, FORMATS, &format!("next to `{key}`"));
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
        self.check_format(at, &[declared]);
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
        // `AsyncAPI` writes only the name of the property.
        let property = if let Node::String(property) = declared.node {
            property.clone()
        } else {
            declared.required_string("propertyName")?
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
                Some(name) if mapping.iter().any(|entry| entry.value == name) => self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    declared.pointer.clone(),
                    format!(
                        "the discriminator value `{name}` is mapped to another schema, so no value selects variant {}",
                        index + 1
                    ),
                ),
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
        Ok(Some(Discriminator { property, mapping }))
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
        // First those that may turn out to be scalars: comparing the types of two fields needs them.
        let (objects, others): (Vec<_>, Vec<_>) = self
            .pending
            .iter()
            .partition(|(_, members)| members.iter().any(|member| matches!(member, Member::Own { .. })));
        let names: Vec<_> = others
            .into_iter()
            .chain(objects)
            .map(|(name, _)| name.clone())
            .collect();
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
        if !self.composes_an_object(&members, active)? {
            active.pop();
            let common = self.common_type(members);
            self.define_alias(name, common);
            return Ok(());
        }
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
                    self.restrict(&mut merged, additional_properties, &pointer);
                }
                Member::Parent { name: parent, pointer } => {
                    self.merge_parent(&mut merged, parent, &pointer, active)?;
                }
                Member::Value { ty, pointer, .. } => self.merge_value(&mut merged, ty, &pointer),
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
        self.absorb_into(name, merged.facets);
        Ok(())
    }

    /// Whether a member of an `allOf` is an object, so that the result is one.
    fn composes_an_object(&mut self, members: &[Member], active: &mut Vec<String>) -> Result<bool> {
        let mut found = false;
        // Do not stop at the first object: this also merges the parents, which the caller needs.
        for member in members {
            found |= match member {
                Member::Own { .. } => true,
                Member::Value { ty, .. } => matches!(ty, Type::Map { .. }),
                Member::Parent { name, .. } => {
                    let target = self.merged_target(name, active)?;
                    matches!(
                        self.types.get(&target).map(|definition| &definition.shape),
                        Some(
                            Shape::Struct { .. }
                                | Shape::Alias {
                                    target: Type::Map { .. }
                                }
                        )
                    )
                }
            };
        }
        Ok(found)
    }

    /// Give `name`, which turned out not to be an object, the type its `allOf` members share.
    fn define_alias(&mut self, name: &str, common: Schema) {
        let Some(definition) = self.types.get_mut(name) else {
            return;
        };
        definition.shape = Shape::Alias { target: common.ty };
        self.absorb_into(name, common.facets);
    }

    /// Add `inner` to the facets of the definition of `name`. Both apply.
    fn absorb_into(&mut self, name: &str, inner: Facets) {
        let Some(definition) = self.types.get_mut(name) else {
            return;
        };
        let pointer = definition.pointer.clone();
        let mut facets = std::mem::take(&mut definition.facets);
        self.absorb(&mut facets, inner, &pointer);
        if let Some(definition) = self.types.get_mut(name) {
            definition.facets = facets;
        }
    }

    /// The type `parent` stands for, with its own `allOf` merged.
    fn merged_target(&mut self, parent: &str, active: &mut Vec<String>) -> Result<String> {
        let target = self.resolve_alias(parent)?;
        self.merge(&target, active)?;
        // The merge may have found that `target` is itself another name for a type.
        self.resolve_alias(&target)
    }

    fn merge_parent(
        &mut self,
        merged: &mut Merged,
        parent: String,
        pointer: &str,
        active: &mut Vec<String>,
    ) -> Result<()> {
        let target = self.merged_target(&parent, active)?;
        let shape = self.types.get(&target).map(|definition| definition.shape.clone());
        if matches!(
            shape,
            Some(
                Shape::Struct { .. }
                    | Shape::Alias {
                        target: Type::Map { .. }
                    }
            )
        ) {
            // The fields are copied, so nothing else says what the parent requires of the whole object.
            for declared in self.inherited_facets(&Type::Named { name: parent.clone() }) {
                self.absorb(&mut merged.facets, declared, pointer);
            }
        }
        match shape {
            Some(Shape::Struct {
                fields,
                additional_properties,
                ..
            }) => {
                self.merge_fields(merged, fields, pointer);
                self.restrict(merged, additional_properties, pointer);
                merged.parents.push(parent);
            }
            Some(Shape::Alias { target }) => self.merge_value(merged, target, pointer),
            _ => self.not_an_object(pointer),
        }
        Ok(())
    }

    /// Merge a member that has no fields into an object.
    fn merge_value(&mut self, merged: &mut Merged, ty: Type, pointer: &str) {
        match ty {
            Type::Any => {}
            Type::Map { values } => {
                if *values != Schema::new(Type::Any) {
                    self.restrict(merged, AdditionalProperties::Typed { values }, pointer);
                }
            }
            _ => self.not_an_object(pointer),
        }
    }

    /// Combine two policies for undeclared properties, keeping the stricter one.
    fn restrict(&mut self, merged: &mut Merged, other: AdditionalProperties, pointer: &str) {
        let current = std::mem::take(&mut merged.additional_properties);
        merged.additional_properties = match (current, other) {
            (AdditionalProperties::Typed { values: inherited }, AdditionalProperties::Typed { values }) => {
                let (values, agree) = self.intersect(*values, *inherited, pointer);
                if !agree {
                    self.diagnostics.push(
                        DiagnosticKind::Conflict,
                        pointer,
                        "`allOf` declares `additionalProperties` with different types; the last one was used",
                    );
                }
                AdditionalProperties::Typed {
                    values: Box::new(values),
                }
            }
            (current, other) if strictness(&other) > strictness(&current) => other,
            (current, _) => current,
        };
    }

    /// Add `fields`, letting a later declaration refine an earlier one of the same name.
    fn merge_fields(&mut self, merged: &mut Merged, fields: Vec<Field>, pointer: &str) {
        for field in fields {
            let Some(existing) = merged.fields.iter_mut().find(|existing| existing.name == field.name) else {
                merged.fields.push(field);
                continue;
            };
            let inherited = std::mem::replace(&mut existing.schema, Schema::new(Type::Any));
            let (schema, agree) = self.intersect(field.schema, inherited, pointer);
            existing.schema = schema;
            existing.required |= field.required;
            if !agree {
                self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    pointer,
                    format!(
                        "`allOf` declares the property `{}` with different types; the last one was used",
                        field.name
                    ),
                );
            }
        }
    }

    /// Combine two schemas that both apply, keeping the narrower type and the annotations of `outer`.
    ///
    /// Returns `false` when neither type narrows the other; the type is then the one of `outer`.
    fn intersect(&mut self, outer: Schema, inner: Schema, pointer: &str) -> (Schema, bool) {
        let both_null = self.accepts_null(&outer) && self.accepts_null(&inner);
        let both_flagged = outer.facets.nullable && inner.facets.nullable;
        let inner_narrows = self.narrows(&outer.ty, &inner.ty);
        let outer_narrows = self.narrows(&inner.ty, &outer.ty);
        // Of two equivalent types, prefer the one that is right about `null`, then the named one.
        let preference = |ty: &Type| {
            (
                both_null || !self.type_accepts_null(ty),
                matches!(ty, Type::Named { .. }),
            )
        };
        let keep_inner = inner_narrows && (!outer_narrows || preference(&inner.ty) > preference(&outer.ty));
        let agree = inner_narrows || outer_narrows;

        let mut facets = outer.facets;
        self.absorb(&mut facets, inner.facets, pointer);
        let (ty, other) = if keep_inner {
            (inner.ty, outer.ty)
        } else {
            (outer.ty, inner.ty)
        };
        if agree && ty != other {
            for declared in self.inherited_facets(&other) {
                self.absorb(&mut facets, declared, pointer);
            }
        }
        let null_by_type = self.type_accepts_null(&ty);
        facets.nullable = both_flagged || (both_null && !null_by_type);
        if agree && null_by_type && !both_null {
            self.diagnostics.push(
                DiagnosticKind::Conflict,
                pointer,
                "only one of two schemas that both apply accepts `null`; its type is used, so `null` is still accepted",
            );
        }
        (Schema { ty, facets }, agree)
    }

    fn accepts_null(&self, schema: &Schema) -> bool {
        schema.facets.nullable || self.type_accepts_null(&schema.ty)
    }

    fn type_accepts_null(&self, ty: &Type) -> bool {
        let (target, declared) = self.unalias(ty);
        matches!(target, Type::Any | Type::Null) || declared.iter().any(|facets| facets.nullable)
    }

    /// What the definitions `ty` refers to say about every value, for a position that stops using `ty`.
    fn inherited_facets(&self, ty: &Type) -> Vec<Facets> {
        self.unalias(ty)
            .1
            .into_iter()
            .map(|declared| Facets {
                read_only: declared.read_only,
                write_only: declared.write_only,
                constraints: declared.constraints.clone(),
                ..Facets::default()
            })
            .collect()
    }

    /// Follow aliases from `ty`. Returns the type they lead to, and the facets of every definition
    /// passed on the way.
    fn unalias<'t>(&'t self, ty: &'t Type) -> (&'t Type, Vec<&'t Facets>) {
        let mut current = ty;
        let mut declared = Vec::new();
        let mut seen = HashSet::new();
        while let Type::Named { name } = current
            && seen.insert(name.as_str())
            && let Some(definition) = self.types.get(name)
        {
            declared.push(&definition.facets);
            let Shape::Alias { target } = &definition.shape else {
                break;
            };
            current = target;
        }
        (current, declared)
    }

    /// Whether every value of `narrow` is evidently a value of `wide`, apart from `null`.
    fn narrows(&self, wide: &Type, narrow: &Type) -> bool {
        let (wide, narrow) = (self.unalias(wide).0, self.unalias(narrow).0);
        if wide == narrow || wide == &Type::Any {
            return true;
        }
        if let Some((base, values)) = self.enumerated(narrow) {
            if let Some((_, allowed)) = self.enumerated(wide) {
                return values.iter().all(|value| allowed.contains(value));
            }
            return matches!(
                (wide, base),
                (Type::String { format: None }, EnumBase::String)
                    | (Type::Boolean, EnumBase::Boolean)
                    | (Type::Integer { format: None }, EnumBase::Integer)
                    | (Type::Number { format: None }, EnumBase::Integer | EnumBase::Number)
            );
        }
        match (wide, narrow) {
            (Type::String { format: None }, Type::String { .. })
            | (Type::Integer { format: None }, Type::Integer { .. })
            | (Type::Number { format: None }, Type::Integer { .. } | Type::Number { .. }) => true,
            (Type::Array { items: open }, Type::Array { .. }) | (Type::Map { values: open }, Type::Map { .. }) => {
                **open == Schema::new(Type::Any)
            }
            _ => false,
        }
    }

    /// The values of a constant or an enum.
    fn enumerated<'t>(&'t self, ty: &'t Type) -> Option<(EnumBase, &'t [Value])> {
        match ty {
            Type::Literal { value } => {
                let values = std::slice::from_ref(value);
                Some((enum_base(values), values))
            }
            Type::Named { name } => match self.types.get(name).map(|definition| &definition.shape) {
                Some(Shape::Enum { base, values }) => Some((*base, values)),
                _ => None,
            },
            _ => None,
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
    /// What the parents say about the whole object.
    facets: Facets,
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
