//! Lowering of JSON Schema to IR types, shared by every front end whose types are JSON Schema.

mod composition;
mod keywords;

use std::collections::HashMap;

use indexmap::IndexMap;

use self::composition::Member;
use super::diagnostic::{DiagnosticKind, Diagnostics};
use super::document::{At, Node, unescape_token};
use super::naming::{NamePool, pascal};
use crate::error::Result;
use crate::ir::{
    AdditionalProperties, ConstraintConflict, EnumBase, Facets, Field, Schema, Shape, Type, TypeDef, TypeOrigin,
    UnionMatching,
};

/// The flavour of JSON Schema a document uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Dialect {
    /// `OpenAPI` 3.0: a subset of draft 5 with `nullable`.
    OpenApi30,
    /// `OpenAPI` 3.1: JSON Schema 2020-12.
    OpenApi31,
    /// `AsyncAPI` 3.0: a superset of draft 7.
    AsyncApi30,
    /// JSON Schema draft 7, which `OpenRPC` uses.
    Draft7,
}

impl Dialect {
    const fn name(self) -> &'static str {
        match self {
            Self::OpenApi30 => "OpenAPI 3.0",
            Self::OpenApi31 => "OpenAPI 3.1",
            Self::AsyncApi30 => "AsyncAPI 3.0",
            Self::Draft7 => "JSON Schema draft 7",
        }
    }

    /// Whether this dialect has the keywords that differ between `OpenAPI` versions as `other` has
    /// them. The ones that 3.1 added all exist in draft 7, which `AsyncAPI` extends.
    fn agrees_with(self, other: Self) -> bool {
        self == other || matches!((self, other), (Self::AsyncApi30 | Self::Draft7, Self::OpenApi31))
    }

    /// The message for keywords beside a `$ref`, in a dialect where they have no effect.
    const fn ignored_reference_siblings(self) -> Option<&'static str> {
        match self {
            Self::OpenApi30 => Some("OpenAPI 3.0 ignores keywords next to `$ref`; they were applied as in 3.1"),
            Self::AsyncApi30 => Some("AsyncAPI 3.0 ignores keywords next to `$ref`; they were applied anyway"),
            Self::Draft7 => Some("JSON Schema draft 7 ignores keywords next to `$ref`; they were applied anyway"),
            Self::OpenApi31 => None,
        }
    }
}

/// What a schema turned out to be.
enum Body {
    /// Usable where it stands.
    Inline(Type),
    /// Needs a [`TypeDef`].
    Define(Shape),
}

/// An inline schema whose lowering has not returned yet.
struct InProgress {
    name: String,
    /// Whether a nested schema refers back to it, which only works if it defines a type.
    referenced: bool,
}

/// Lowers schemas and collects the types they define.
///
/// `hint` arguments are the name an inline shape gets if it needs one.
pub(super) struct SchemaLowering<'a> {
    root: At<'a>,
    dialect: Dialect,
    /// Pointer prefix of named schemas, such as `/components/schemas/`.
    prefix: &'static str,
    pub(super) names: NamePool,
    pub(super) diagnostics: Diagnostics,
    types: IndexMap<String, TypeDef>,
    /// Finished inline schemas by pointer, so a shared component defines its types once.
    lowered: HashMap<String, Schema>,
    /// The inline schemas being lowered, for references back to them.
    in_progress: HashMap<String, InProgress>,
    /// Structs whose `allOf` members are merged once every type exists.
    pending: IndexMap<String, Vec<Member>>,
}

impl<'a> SchemaLowering<'a> {
    pub(super) fn new(root: At<'a>, dialect: Dialect, prefix: &'static str) -> Self {
        Self {
            root,
            dialect,
            prefix,
            names: NamePool::default(),
            diagnostics: Diagnostics::default(),
            types: IndexMap::new(),
            lowered: HashMap::new(),
            in_progress: HashMap::new(),
            pending: IndexMap::new(),
        }
    }

    /// Lower every named schema. Call this once, before lowering inline schemas, so that a
    /// synthesised name never takes the name of a component.
    pub(super) fn define_components(&mut self, components: &[(&'a str, At<'a>)]) -> Result<()> {
        for (name, at) in components {
            // Equivalent component names stay as they are: the spec may distinguish them by case.
            self.names.reserve(name);
            if name.is_empty() {
                return Err(at.invalid("a schema name must not be empty"));
            }
        }
        for (name, at) in components {
            let mut facets = Facets::default();
            let shape = match self.body(at, name, &mut facets)? {
                Body::Inline(target) => Shape::Alias { target },
                Body::Define(shape) => shape,
            };
            self.define(name, TypeOrigin::Component, &at.pointer, shape, facets);
        }
        Ok(())
    }

    /// Lower an inline schema.
    pub(super) fn lower(&mut self, at: &At<'a>, hint: &str) -> Result<Schema> {
        if let Some(schema) = self.lowered.get(&at.pointer) {
            return Ok(schema.clone());
        }
        if let Some(active) = self.in_progress.get_mut(&at.pointer) {
            active.referenced = true;
            return Ok(Schema::new(Type::Named {
                name: active.name.clone(),
            }));
        }
        let name = self.names.claim(hint);
        self.in_progress.insert(
            at.pointer.clone(),
            InProgress {
                name: name.clone(),
                referenced: false,
            },
        );
        let mut facets = Facets::default();
        let body = self.body(at, &name, &mut facets)?;
        let referenced = self
            .in_progress
            .remove(&at.pointer)
            .is_some_and(|active| active.referenced);
        if referenced && matches!(body, Body::Inline(_)) {
            return Err(at.invalid("the schema contains itself and has no name; move it to a component"));
        }
        let schema = Schema {
            ty: self.hoist(body, &name, &at.pointer),
            facets,
        };
        self.lowered.insert(at.pointer.clone(), schema.clone());
        Ok(schema)
    }

    /// Merge inherited fields, check that every alias leads to a shape, and return the types.
    pub(super) fn finish(mut self) -> Result<(IndexMap<String, TypeDef>, Diagnostics)> {
        self.merge_pending()?;
        self.check_aliases()?;
        Ok((self.types, self.diagnostics))
    }

    /// Turn a body into a type, defining `name` when it needs a definition and releasing it if not.
    fn hoist(&mut self, body: Body, name: &str, pointer: &str) -> Type {
        match body {
            Body::Inline(ty) => {
                self.names.release(name);
                ty
            }
            Body::Define(shape) => {
                self.define(name, TypeOrigin::Inline, pointer, shape, Facets::default());
                Type::Named { name: name.to_owned() }
            }
        }
    }

    fn define(&mut self, name: &str, origin: TypeOrigin, pointer: &str, shape: Shape, facets: Facets) {
        self.types.insert(
            name.to_owned(),
            TypeDef {
                name: name.to_owned(),
                origin,
                pointer: pointer.to_owned(),
                shape,
                facets,
            },
        );
    }

    /// Lower the schema at `at`, adding what it says about its position to `facets`.
    fn body(&mut self, at: &At<'a>, name: &str, facets: &mut Facets) -> Result<Body> {
        match at.node {
            Node::Bool(accepts) => {
                self.expect_dialect(at, Dialect::OpenApi31, "a boolean schema");
                if !accepts {
                    self.unsupported(&at.pointer, "a schema that accepts no value was widened to any value");
                }
                return Ok(Body::Inline(Type::Any));
            }
            Node::Object(_) => {}
            _ => return Err(at.expected("a schema")),
        }
        if at.has("$ref") {
            self.check_reference_siblings(at);
            let own = self.facets(at)?;
            self.absorb(facets, own, &at.pointer);
            return self.reference(at, name, facets).map(Body::Inline);
        }
        self.check_keywords(at);
        let own = self.facets(at)?;
        self.absorb(facets, own, &at.pointer);
        self.shape(at, name, facets)
    }

    /// Resolve the `$ref` of `at`.
    fn reference(&mut self, at: &At<'a>, hint: &str, facets: &mut Facets) -> Result<Type> {
        let reference = at.required_string("$ref")?;
        let Some(fragment) = reference.strip_prefix('#') else {
            self.diagnostics.push(
                DiagnosticKind::ExternalReference,
                at.pointer.clone(),
                format!("external reference `{reference}` was not read; its type is any value"),
            );
            return Ok(Type::Any);
        };
        let target = self
            .root
            .follow(fragment)
            .ok_or_else(|| at.invalid(format!("unresolved reference `{reference}`")))?;
        if let Some(name) = self.component_name(&target.pointer) {
            return Ok(Type::Named { name });
        }
        let schema = self.lower(&target, hint)?;
        self.absorb(facets, schema.facets, &target.pointer);
        Ok(schema.ty)
    }

    /// Add `inner`, the facets of the schema at `pointer`, to `facets`. Both apply.
    fn absorb(&mut self, facets: &mut Facets, inner: Facets, pointer: &str) {
        for ConstraintConflict { keyword, kept, lost } in facets.absorb(inner) {
            self.diagnostics.push(
                DiagnosticKind::Conflict,
                pointer,
                format!("the `{keyword}` values `{kept}` and `{lost}` both apply; only `{kept}` was used"),
            );
        }
    }

    /// The component a pointer names, if it names a whole component.
    fn component_name(&self, pointer: &str) -> Option<String> {
        let token = pointer.strip_prefix(self.prefix)?;
        (!token.contains('/')).then(|| unescape_token(token))
    }

    fn shape(&mut self, at: &At<'a>, name: &str, facets: &mut Facets) -> Result<Body> {
        if let Some(value) = at.get("const") {
            self.report_left_out(at, &["allOf", "anyOf", "oneOf", "discriminator"], "next to `const`");
            return Ok(Body::Inline(if value.node == &Node::Null {
                Type::Null
            } else {
                Type::Literal {
                    value: value.node.to_value(),
                }
            }));
        }
        if let Some(values) = at.get("enum")
            && let Some(body) = self.enumeration(&values, facets)?
        {
            self.report_left_out(at, &["allOf", "anyOf", "oneOf", "discriminator"], "next to `enum`");
            self.check_enum_type(at, &values)?;
            return Ok(body);
        }
        if at.has("allOf")
            && let Some(body) = self.all_of(at, name, facets)?
        {
            return Ok(body);
        }
        if let Some(key) = at.first_of(&["oneOf", "anyOf"])
            && let Some(body) = self.union(at, key, name, facets)?
        {
            return Ok(body);
        }
        if at.has("discriminator") && at.first_of(&["oneOf", "anyOf"]).is_none() {
            self.unsupported(
                &format!("{}/discriminator", at.pointer),
                "a discriminator without `oneOf` or `anyOf` was left out",
            );
        }
        let types = self.declared_types(at, facets)?;
        self.check_format(at, &types);
        match types.as_slice() {
            [] if at
                .first_of(&["properties", "required", "additionalProperties"])
                .is_some() =>
            {
                self.object(at, name)
            }
            [] if at.has("items") => self.typed(at, "array", name),
            [] if at.has("type") => Ok(Body::Inline(Type::Null)),
            [] => Ok(Body::Inline(Type::Any)),
            [only] => self.typed(at, only, name),
            several => self.type_array(at, several, name),
        }
    }

    /// The `type` keyword without `null`, which becomes [`Facets::nullable`] unless it is alone.
    fn declared_types(&mut self, at: &At<'a>, facets: &mut Facets) -> Result<Vec<&'a str>> {
        let Some(declared) = at.get("type") else {
            return Ok(Vec::new());
        };
        if !matches!(declared.node, Node::Array(_)) {
            let name = declared.string()?;
            if name == "null" {
                self.expect_dialect(&declared, Dialect::OpenApi31, "the type `null`");
                return Ok(Vec::new());
            }
            return Ok(vec![name]);
        }
        self.expect_dialect(&declared, Dialect::OpenApi31, "a `type` array");
        let mut names = declared.items()?.iter().map(At::string).collect::<Result<Vec<_>>>()?;
        if names.is_empty() {
            return Err(declared.invalid("a `type` array must not be empty"));
        }
        let declared_count = names.len();
        names.retain(|name| *name != "null");
        if names.len() < declared_count && !names.is_empty() {
            facets.nullable = true;
        }
        Ok(names)
    }

    /// `type: [string, integer]` as a union with one variant per type.
    fn type_array(&mut self, at: &At<'a>, types: &[&'a str], name: &str) -> Result<Body> {
        let mut variants = Vec::with_capacity(types.len());
        for declared in types {
            let variant_name = self.names.claim(&format!("{name}{}", pascal(declared)));
            let body = self.typed(at, declared, &variant_name)?;
            variants.push(Schema::new(self.hoist(body, &variant_name, &at.pointer)));
        }
        Ok(Body::Define(Shape::Union {
            matching: UnionMatching::Any,
            variants,
            discriminator: None,
        }))
    }

    /// Lower the keywords of `at` that apply to values of type `declared`.
    fn typed(&mut self, at: &At<'a>, declared: &str, name: &str) -> Result<Body> {
        Ok(Body::Inline(match declared {
            "string" => Type::String {
                format: self.string_format(at)?,
            },
            "integer" => Type::Integer {
                format: at.opt_string("format")?,
            },
            "number" => Type::Number {
                format: at.opt_string("format")?,
            },
            "boolean" => Type::Boolean,
            "null" => Type::Null,
            "array" => Type::Array {
                items: Box::new(self.items(at, name)?),
            },
            "object" => return self.object(at, name),
            other => return Err(at.invalid(format!("unknown schema type `{other}`"))),
        }))
    }

    fn items(&mut self, at: &At<'a>, name: &str) -> Result<Schema> {
        match at.get("items") {
            Some(items)
                if matches!(self.dialect, Dialect::AsyncApi30 | Dialect::Draft7)
                    && matches!(items.node, Node::Array(_)) =>
            {
                self.unsupported(&items.pointer, "the types of a tuple were widened to any value");
                Ok(Schema::new(Type::Any))
            }
            // With `prefixItems`, `items` describes only the rest of the array.
            Some(items) if !at.has("prefixItems") => self.lower(&items, &format!("{name}Item")),
            _ => Ok(Schema::new(Type::Any)),
        }
    }

    fn object(&mut self, at: &At<'a>, name: &str) -> Result<Body> {
        let mut fields = self.fields(at, name)?;
        for required in at.strings_of("required")? {
            require_field(&mut fields, &required);
        }
        let additional_properties = self.additional_properties(at, name)?;
        if fields.is_empty() {
            let values = match additional_properties {
                AdditionalProperties::Unspecified | AdditionalProperties::Allowed => Schema::new(Type::Any),
                AdditionalProperties::Typed { values } => *values,
                AdditionalProperties::Forbidden => {
                    return Ok(Body::Define(Shape::Struct {
                        fields,
                        additional_properties: AdditionalProperties::Forbidden,
                        parents: Vec::new(),
                    }));
                }
            };
            return Ok(Body::Inline(Type::Map {
                values: Box::new(values),
            }));
        }
        Ok(Body::Define(Shape::Struct {
            fields,
            additional_properties,
            parents: Vec::new(),
        }))
    }

    /// The `properties` of `at`, not yet marked required.
    fn fields(&mut self, at: &At<'a>, name: &str) -> Result<Vec<Field>> {
        at.entries_of("properties")?
            .into_iter()
            .map(|(property, schema)| {
                Ok(Field {
                    name: property.to_owned(),
                    required: false,
                    schema: self.lower(&schema, &format!("{name}{}", pascal(property)))?,
                })
            })
            .collect()
    }

    fn additional_properties(&mut self, at: &At<'a>, name: &str) -> Result<AdditionalProperties> {
        Ok(match at.get("additionalProperties") {
            None => AdditionalProperties::Unspecified,
            Some(At {
                node: Node::Bool(true), ..
            }) => AdditionalProperties::Allowed,
            Some(At {
                node: Node::Bool(false),
                ..
            }) => AdditionalProperties::Forbidden,
            Some(values) => AdditionalProperties::Typed {
                values: Box::new(self.lower(&values, &format!("{name}Value"))?),
            },
        })
    }

    /// Lower `enum`. `None` means the list is empty and the rest of the schema decides.
    fn enumeration(&mut self, at: &At<'a>, facets: &mut Facets) -> Result<Option<Body>> {
        let items = at.items()?;
        if items.is_empty() {
            self.unsupported(&at.pointer, "an empty `enum` was ignored");
            return Ok(None);
        }
        let mut values = Vec::with_capacity(items.len());
        for item in &items {
            let value = item.node.to_value();
            if values.contains(&value) {
                self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    item.pointer.clone(),
                    "a repeated `enum` value was left out",
                );
            } else {
                values.push(value);
            }
        }
        let total = values.len();
        values.retain(|value| !value.is_null());
        if values.is_empty() {
            return Ok(Some(Body::Inline(Type::Null)));
        }
        if values.len() < total {
            facets.nullable = true;
        }
        Ok(Some(Body::Define(Shape::Enum {
            base: enum_base(&values),
            values,
        })))
    }

    /// Report the values of an `enum` that no `type` declared beside it accepts. They stay in the enum.
    fn check_enum_type(&mut self, at: &At<'a>, values: &At<'a>) -> Result<()> {
        let Some(declared) = at.get("type") else {
            return Ok(());
        };
        let types = if matches!(declared.node, Node::Array(_)) {
            declared.items()?.iter().map(At::string).collect::<Result<Vec<_>>>()?
        } else {
            vec![declared.string()?]
        };
        for item in values.items()? {
            let value = item.node.to_value();
            if !value.is_null() && !types.iter().any(|name| accepts(name, &value)) {
                self.diagnostics.push(
                    DiagnosticKind::Conflict,
                    item.pointer,
                    "an `enum` value that the declared `type` does not accept; the type was ignored",
                );
            }
        }
        Ok(())
    }

    /// Report the keywords that refine a string or number when none of `types` is one.
    fn check_format(&mut self, at: &At<'a>, types: &[&str]) {
        const CONTEXT: &str = "that applies to none of the declared types";
        if !types
            .iter()
            .any(|name| matches!(*name, "string" | "integer" | "number"))
        {
            self.report_left_out(at, &["format"], CONTEXT);
        }
        if !types.contains(&"string") {
            self.report_left_out(at, &["contentEncoding", "contentMediaType"], CONTEXT);
        }
    }

    /// Report each of `keys` that `at` has. `context` completes "`key` ... was left out".
    fn report_left_out(&mut self, at: &At<'a>, keys: &[&str], context: &str) {
        for key in keys {
            if let Some(member) = at.get(key) {
                self.unsupported(&member.pointer, format!("`{key}` {context} was left out"));
            }
        }
    }

    fn unsupported(&mut self, pointer: &str, message: impl Into<String>) {
        self.diagnostics.push(DiagnosticKind::Unsupported, pointer, message);
    }
}

/// Mark the field `name` as required, adding it with any type when no `properties` declares it.
fn require_field(fields: &mut Vec<Field>, name: &str) {
    if let Some(field) = fields.iter_mut().find(|field| field.name == name) {
        field.required = true;
    } else {
        fields.push(Field {
            name: name.to_owned(),
            required: true,
            schema: Schema::new(Type::Any),
        });
    }
}

/// Whether the schema type `name` accepts `value`.
fn accepts(name: &str, value: &serde_json::Value) -> bool {
    match name {
        "string" => value.is_string(),
        "integer" => {
            value.is_i64() || value.is_u64() || value.as_f64().is_some_and(|number| number.fract().abs() < f64::EPSILON)
        }
        "number" => value.is_number(),
        "boolean" => value.is_boolean(),
        "array" => value.is_array(),
        "object" => value.is_object(),
        _ => false,
    }
}

fn enum_base(values: &[serde_json::Value]) -> EnumBase {
    if values.iter().all(serde_json::Value::is_string) {
        EnumBase::String
    } else if values.iter().all(|value| value.is_i64() || value.is_u64()) {
        EnumBase::Integer
    } else if values.iter().all(serde_json::Value::is_number) {
        EnumBase::Number
    } else if values.iter().all(serde_json::Value::is_boolean) {
        EnumBase::Boolean
    } else {
        EnumBase::Mixed
    }
}
