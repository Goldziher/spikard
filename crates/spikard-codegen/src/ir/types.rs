//! Named types, and the schemas that refer to them.

use serde::Serialize;
use serde_json::{Number, Value};

/// A named object, enum, union or alias.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TypeDef {
    /// The component name verbatim, or a synthesised `PascalCase` name for an inline shape. Unique
    /// within [`Api::types`](super::Api::types).
    pub name: String,
    pub origin: TypeOrigin,
    /// JSON Pointer to the schema in the source document.
    pub pointer: String,
    pub shape: Shape,
    /// Facets declared on a component. They apply everywhere the type is used: a nullable component
    /// makes every reference to it nullable. An inline shape has a single position, so its facets
    /// are on the [`Schema`] there and this field is empty.
    #[serde(flatten)]
    pub facets: Facets,
}

/// Whether the spec named a type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TypeOrigin {
    /// Declared under a name in the document's components.
    Component,
    /// Written inline and named by the front end.
    Inline,
}

/// What a [`TypeDef`] declares.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Shape {
    Struct {
        /// All fields, including the ones inherited from `parents`.
        fields: Vec<Field>,
        additional_properties: AdditionalProperties,
        /// Names of the types an `allOf` composed, for back ends that render inheritance.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        parents: Vec<String>,
    },
    Enum {
        base: EnumBase,
        /// The allowed values, without `null`: that is [`Facets::nullable`].
        values: Vec<Value>,
    },
    Union {
        matching: UnionMatching,
        /// At least two variants, without `null`: that is [`Facets::nullable`].
        variants: Vec<Schema>,
        #[serde(skip_serializing_if = "Option::is_none")]
        discriminator: Option<Discriminator>,
    },
    /// Another name for a scalar, collection or named type.
    Alias { target: Type },
}

/// One property of a [`Shape::Struct`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Field {
    /// The property name on the wire.
    pub name: String,
    /// Whether the property must be present. Independent of [`Facets::nullable`].
    pub required: bool,
    pub schema: Schema,
}

/// What a [`Shape::Struct`] accepts besides its fields.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(tag = "policy", rename_all = "snake_case")]
pub enum AdditionalProperties {
    /// The spec does not say; JSON Schema then accepts them.
    #[default]
    Unspecified,
    Allowed,
    Forbidden,
    Typed {
        values: Box<Schema>,
    },
}

/// The scalar type shared by the values of a [`Shape::Enum`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EnumBase {
    String,
    Integer,
    Number,
    Boolean,
    /// Values of different types, or arrays and objects.
    Mixed,
}

/// How many variants of a [`Shape::Union`] a value may match.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UnionMatching {
    /// Exactly one (`oneOf`).
    One,
    /// One or more (`anyOf`, and a `type` array).
    Any,
}

/// The property that selects a union variant.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Discriminator {
    pub property: String,
    /// Tag values, with the implicit ones (the component name) written out.
    pub mapping: Vec<DiscriminatorMapping>,
}

/// One value of a [`Discriminator`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DiscriminatorMapping {
    pub value: String,
    /// Name of the [`TypeDef`] the value selects.
    pub type_name: String,
}

/// A type at one position (field, parameter, item, body) and the facets that apply there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Schema {
    #[serde(flatten)]
    pub ty: Type,
    #[serde(flatten)]
    pub facets: Facets,
}

impl Schema {
    /// A schema of type `ty` without facets.
    #[must_use]
    pub fn new(ty: Type) -> Self {
        Self {
            ty,
            facets: Facets::default(),
        }
    }

    /// The name of the [`TypeDef`] this refers to, if it refers to one directly.
    #[must_use]
    pub fn type_name(&self) -> Option<&str> {
        match &self.ty {
            Type::Named { name } => Some(name),
            _ => None,
        }
    }
}

/// A type that needs no definition of its own, or a reference to one that has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Type {
    /// Any JSON value. A front end produces it for an unconstrained schema, and with a diagnostic
    /// for a schema it cannot represent.
    Any,
    Null,
    Boolean,
    Integer {
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    Number {
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    /// Text, or bytes when `format` is `byte` (base64) or `binary`.
    String {
        #[serde(skip_serializing_if = "Option::is_none")]
        format: Option<String>,
    },
    /// Exactly one value (`const`).
    Literal {
        value: Value,
    },
    Array {
        items: Box<Schema>,
    },
    /// An object with arbitrary keys.
    Map {
        values: Box<Schema>,
    },
    /// A reference to [`Api::types`](super::Api::types).
    Named {
        name: String,
    },
}

/// Everything about a schema except its type.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Facets {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub nullable: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub read_only: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub write_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(skip_serializing_if = "Constraints::is_empty")]
    pub constraints: Constraints,
    #[serde(skip_serializing_if = "Docs::is_empty")]
    pub docs: Docs,
}

impl Facets {
    /// Fill what `self` leaves open from `inner`, the facets of a schema that `self` wraps.
    pub(crate) fn absorb(&mut self, inner: Self) {
        self.nullable |= inner.nullable;
        self.read_only |= inner.read_only;
        self.write_only |= inner.write_only;
        self.default = self.default.take().or(inner.default);
        self.constraints.absorb(inner.constraints);
        self.docs.absorb(inner.docs);
    }
}

/// Validation keywords. Exclusive bounds are values, as in JSON Schema 2020-12.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Constraints {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub minimum: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maximum: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusive_minimum: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exclusive_maximum: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub multiple_of: Option<Number>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_items: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_items: Option<u64>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub unique_items: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_properties: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_properties: Option<u64>,
}

impl Constraints {
    /// Whether no constraint is set.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn absorb(&mut self, inner: Self) {
        self.minimum = self.minimum.take().or(inner.minimum);
        self.maximum = self.maximum.take().or(inner.maximum);
        self.exclusive_minimum = self.exclusive_minimum.take().or(inner.exclusive_minimum);
        self.exclusive_maximum = self.exclusive_maximum.take().or(inner.exclusive_maximum);
        self.multiple_of = self.multiple_of.take().or(inner.multiple_of);
        self.min_length = self.min_length.or(inner.min_length);
        self.max_length = self.max_length.or(inner.max_length);
        self.pattern = self.pattern.take().or(inner.pattern);
        self.min_items = self.min_items.or(inner.min_items);
        self.max_items = self.max_items.or(inner.max_items);
        self.unique_items |= inner.unique_items;
        self.min_properties = self.min_properties.or(inner.min_properties);
        self.max_properties = self.max_properties.or(inner.max_properties);
    }
}

/// Human-readable documentation. Every string is untrusted spec text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Docs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub deprecated: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub examples: Vec<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_docs: Option<ExternalDocs>,
}

impl Docs {
    /// Whether there is nothing to document.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn absorb(&mut self, inner: Self) {
        self.title = self.title.take().or(inner.title);
        self.summary = self.summary.take().or(inner.summary);
        self.description = self.description.take().or(inner.description);
        self.deprecated |= inner.deprecated;
        if self.examples.is_empty() {
            self.examples = inner.examples;
        }
        self.external_docs = self.external_docs.take().or(inner.external_docs);
    }
}

/// A link to documentation outside the spec.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ExternalDocs {
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}
