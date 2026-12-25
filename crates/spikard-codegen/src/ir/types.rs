//! Named types, and the schemas that refer to them.

use std::cmp::Ordering;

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
    /// are on the [`Schema`] there. This field then only has what an `allOf` took over from the
    /// components it composed.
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
    /// Add `inner`, the facets of a schema that `self` wraps.
    ///
    /// Both sets of constraints apply, so the stricter value of each stays. Annotations of `self` win.
    /// Returns the constraints of `inner` that one value cannot express together with those of `self`;
    /// they are left out.
    #[must_use = "the constraints that were left out have to be reported"]
    pub(crate) fn absorb(&mut self, inner: Self) -> Vec<ConstraintConflict> {
        self.nullable |= inner.nullable;
        self.read_only |= inner.read_only;
        self.write_only |= inner.write_only;
        self.default = self.default.take().or(inner.default);
        self.docs.absorb(inner.docs);
        self.constraints.absorb(inner.constraints)
    }
}

/// Two values of one keyword that both apply and that no single value can express.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConstraintConflict {
    pub(crate) keyword: &'static str,
    pub(crate) kept: String,
    pub(crate) lost: String,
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

    fn absorb(&mut self, inner: Self) -> Vec<ConstraintConflict> {
        use Ordering::{Greater, Less};

        keep_number(&mut self.minimum, inner.minimum, Greater);
        keep_number(&mut self.maximum, inner.maximum, Less);
        keep_number(&mut self.exclusive_minimum, inner.exclusive_minimum, Greater);
        keep_number(&mut self.exclusive_maximum, inner.exclusive_maximum, Less);
        self.min_length = self.min_length.max(inner.min_length);
        self.max_length = smaller(self.max_length, inner.max_length);
        self.min_items = self.min_items.max(inner.min_items);
        self.max_items = smaller(self.max_items, inner.max_items);
        self.unique_items |= inner.unique_items;
        self.min_properties = self.min_properties.max(inner.min_properties);
        self.max_properties = smaller(self.max_properties, inner.max_properties);

        let mut conflicts = Vec::new();
        if let Some(other) = inner.multiple_of {
            match &self.multiple_of {
                None => self.multiple_of = Some(other),
                Some(kept) if compare(kept, &other) == Ordering::Equal => {}
                Some(kept) => match common_multiple(kept, &other) {
                    Some(multiple) => self.multiple_of = Some(multiple.into()),
                    None => conflicts.push(ConstraintConflict {
                        keyword: "multipleOf",
                        kept: kept.to_string(),
                        lost: other.to_string(),
                    }),
                },
            }
        }
        if let Some(other) = inner.pattern {
            match &self.pattern {
                None => self.pattern = Some(other),
                Some(kept) if *kept == other => {}
                Some(kept) => conflicts.push(ConstraintConflict {
                    keyword: "pattern",
                    kept: kept.clone(),
                    lost: other,
                }),
            }
        }
        conflicts
    }
}

/// Replace `kept` with `other` if `other` compares as `stricter`, or if there is nothing to keep.
fn keep_number(kept: &mut Option<Number>, other: Option<Number>, stricter: Ordering) {
    if let Some(other) = other
        && kept.as_ref().is_none_or(|kept| compare(&other, kept) == stricter)
    {
        *kept = Some(other);
    }
}

/// The smaller of two upper bounds, where `None` is no bound.
fn smaller(left: Option<u64>, right: Option<u64>) -> Option<u64> {
    left.into_iter().chain(right).min()
}

fn compare(left: &Number, right: &Number) -> Ordering {
    match (left.as_i128(), right.as_i128()) {
        (Some(left), Some(right)) => left.cmp(&right),
        _ => left.as_f64().partial_cmp(&right.as_f64()).unwrap_or(Ordering::Equal),
    }
}

/// The least common multiple of two integers. `None` for fractions and when it is too large.
fn common_multiple(left: &Number, right: &Number) -> Option<u64> {
    let (left, right) = (left.as_u64()?, right.as_u64()?);
    let (mut divisor, mut rest) = (left, right);
    while rest != 0 {
        (divisor, rest) = (rest, divisor % rest);
    }
    left.checked_div(divisor)?.checked_mul(right)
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

#[cfg(test)]
mod tests {
    use super::{Constraints, Number};

    fn number(value: f64) -> Option<Number> {
        Number::from_f64(value)
    }

    #[test]
    fn the_stricter_of_two_constraints_stays() {
        let loose = Constraints {
            minimum: Some(1.into()),
            maximum: Some(10.into()),
            exclusive_minimum: number(0.5),
            exclusive_maximum: Some(20.into()),
            multiple_of: Some(4.into()),
            min_length: Some(1),
            max_length: Some(10),
            pattern: Some("^a".to_owned()),
            min_items: None,
            max_items: Some(10),
            unique_items: false,
            min_properties: Some(1),
            max_properties: None,
        };
        let strict = Constraints {
            minimum: Some(2.into()),
            maximum: number(9.5),
            exclusive_minimum: Some(1.into()),
            exclusive_maximum: Some(19.into()),
            multiple_of: Some(6.into()),
            min_length: Some(2),
            max_length: Some(9),
            pattern: None,
            min_items: Some(2),
            max_items: Some(9),
            unique_items: true,
            min_properties: Some(2),
            max_properties: Some(9),
        };
        let expected = Constraints {
            multiple_of: Some(12.into()),
            pattern: loose.pattern.clone(),
            ..strict.clone()
        };
        for (mut outer, inner) in [(loose.clone(), strict.clone()), (strict, loose)] {
            let conflicts = outer.absorb(inner);
            assert!(conflicts.is_empty(), "{conflicts:?}");
            assert_eq!(outer, expected);
        }
    }

    #[test]
    fn constraints_that_cannot_be_combined_are_returned() {
        let with = |pattern: &str, multiple_of| Constraints {
            pattern: Some(pattern.to_owned()),
            multiple_of: number(multiple_of),
            ..Constraints::default()
        };
        let mut outer = with("^a", 0.5);
        let conflicts: Vec<_> = outer
            .absorb(with("b$", 0.2))
            .into_iter()
            .map(|conflict| (conflict.keyword, conflict.kept, conflict.lost))
            .collect();
        let conflict = |keyword, kept: &str, lost: &str| (keyword, kept.to_owned(), lost.to_owned());
        assert_eq!(
            conflicts,
            [conflict("multipleOf", "0.5", "0.2"), conflict("pattern", "^a", "b$")]
        );
        assert_eq!(outer, with("^a", 0.5));
        assert!(outer.absorb(with("^a", 0.5)).is_empty());
    }
}
