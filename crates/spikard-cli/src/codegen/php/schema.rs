//! The PHP types and classes for the schemas of an `OpenAPI` document.
//!
//! A class is defined when the first type names it, so a type never refers to a class that is missing.

use super::{pointer_token, wire_note};
use openapiv3::{
    AdditionalProperties, AnySchema, OpenAPI, ReferenceOr, Schema, SchemaKind, StringFormat, Type,
    VariantOrUnknownOrEmpty,
};
use spikard_codegen::escape::{IdentifierKind, Language, Scope, php};
use spikard_codegen::frontend::{Diagnostic, DiagnosticKind};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Debug;

const SCHEMAS: &str = "#/components/schemas/";
const UUID_CLASS: &str = "UuidValue";
const UUID_DEFINITION: &str = r"/**
 * UUID value object
 */
readonly class UuidValue
{
    public function __construct(public string $value)
    {
        if (!preg_match('/^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$/', $value)) {
            throw new \InvalidArgumentException('Invalid UUID value');
        }
    }

    public function __toString(): string
    {
        return $this->value;
    }
}

";

/// A type in the notation of a declaration and in that of `PHPDoc`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PhpType {
    native: String,
    doc: String,
    nullable: bool,
}

impl PhpType {
    fn new(native: &str, doc: impl Into<String>) -> Self {
        Self {
            native: native.to_owned(),
            doc: doc.into(),
            nullable: false,
        }
    }

    fn named(name: &str) -> Self {
        Self::new(name, name)
    }

    pub(super) fn mixed() -> Self {
        Self::named("mixed")
    }

    /// The type of a decoded JSON value about which the document says nothing.
    pub(super) fn any_array() -> Self {
        Self::new("array", "array<string, mixed>")
    }

    /// A list of literals, or `native` when there are none.
    fn literals<T: Debug>(native: &str, values: &[Option<T>]) -> Self {
        let literals: Vec<_> = values.iter().flatten().map(|value| format!("{value:?}")).collect();
        let doc = if literals.is_empty() {
            native.to_owned()
        } else {
            literals.join("|")
        };
        Self::new(native, doc).or_null(values.iter().any(Option::is_none))
    }

    pub(super) const fn or_null(mut self, nullable: bool) -> Self {
        self.nullable |= nullable;
        self
    }

    /// The type of a parameter, a property or a return value. PHP refuses `?mixed`.
    pub(super) fn hint(&self) -> String {
        if self.nullable && self.native != "mixed" {
            format!("?{}", self.native)
        } else {
            self.native.clone()
        }
    }

    pub(super) fn phpdoc(&self) -> String {
        if self.nullable && self.doc != "mixed" {
            format!("{}|null", self.doc)
        } else {
            self.doc.clone()
        }
    }
}

/// Where a schema is in the document, and how a class for it is called.
#[derive(Debug, Clone)]
pub(super) struct Place {
    pub(super) pointer: String,
    pub(super) name: String,
}

impl Place {
    fn child(&self, pointer: &str, name: &str) -> Self {
        Self {
            pointer: format!("{}/{pointer}", self.pointer),
            name: format!("{} {name}", self.name),
        }
    }
}

/// What a schema becomes in PHP.
enum Kind<'a> {
    Type(PhpType),
    Enum(Vec<&'a str>),
    Object(Object<'a>),
    List(Option<&'a ReferenceOr<Box<Schema>>>),
    /// Another schema, which is at the pointer
    Same(&'a ReferenceOr<Schema>, String),
}

struct Field<'a> {
    name: &'a str,
    schema: &'a ReferenceOr<Box<Schema>>,
    pointer: String,
    /// The component that declares the property, if it is not the schema itself
    owner: Option<&'a str>,
}

/// The properties of an object with those of its `allOf` members.
#[derive(Default)]
struct Object<'a> {
    fields: Vec<Field<'a>>,
    required: BTreeSet<&'a str>,
    additional: Option<(&'a AdditionalProperties, String)>,
    unsupported: Vec<Diagnostic>,
}

impl<'a> Object<'a> {
    /// Add what `schema` declares. The result is `false` if it is not a schema for objects.
    fn collect(
        &mut self,
        spec: &'a OpenAPI,
        schema: &'a Schema,
        pointer: &str,
        owner: Option<&'a str>,
        seen: &mut BTreeSet<&'a str>,
    ) -> bool {
        match &schema.schema_kind {
            SchemaKind::Type(Type::Object(object)) => {
                self.add(
                    &object.properties,
                    &object.required,
                    object.additional_properties.as_ref(),
                    pointer,
                    owner,
                );
                true
            }
            SchemaKind::AllOf { all_of } => self.collect_all(spec, all_of, pointer, owner, seen),
            SchemaKind::OneOf { .. } => self.unchecked(pointer, "oneOf"),
            SchemaKind::AnyOf { .. } => self.unchecked(pointer, "anyOf"),
            SchemaKind::Not { .. } => self.unchecked(pointer, "not"),
            SchemaKind::Any(any) => {
                if any.typ.as_deref().is_some_and(|name| name != "object")
                    || any.items.is_some()
                    || !any.enumeration.is_empty()
                {
                    return false;
                }
                for keyword in alternatives(any) {
                    self.unchecked(pointer, keyword);
                }
                self.add(
                    &any.properties,
                    &any.required,
                    any.additional_properties.as_ref(),
                    pointer,
                    owner,
                );
                self.collect_all(spec, &any.all_of, pointer, owner, seen)
            }
            SchemaKind::Type(_) => false,
        }
    }

    fn collect_all(
        &mut self,
        spec: &'a OpenAPI,
        members: &'a [ReferenceOr<Schema>],
        pointer: &str,
        owner: Option<&'a str>,
        seen: &mut BTreeSet<&'a str>,
    ) -> bool {
        members.iter().enumerate().all(|(index, member)| match member {
            ReferenceOr::Item(schema) => self.collect(spec, schema, &format!("{pointer}/allOf/{index}"), owner, seen),
            ReferenceOr::Reference { reference } => {
                let Some((name, schema)) = component(spec, reference) else {
                    return false;
                };
                // A member that leads back here adds nothing.
                !seen.insert(name) || self.collect(spec, schema, &component_pointer(name), Some(name), seen)
            }
        })
    }

    fn unchecked(&mut self, pointer: &str, keyword: &str) -> bool {
        self.unsupported.push(not_carried(pointer, keyword));
        true
    }

    fn add(
        &mut self,
        properties: impl IntoIterator<Item = (&'a String, &'a ReferenceOr<Box<Schema>>)>,
        required: &'a [String],
        additional: Option<&'a AdditionalProperties>,
        pointer: &str,
        owner: Option<&'a str>,
    ) {
        for (name, schema) in properties {
            let field = Field {
                name,
                schema,
                pointer: format!("{pointer}/properties/{}", pointer_token(name)),
                owner,
            };
            let Some(known) = self.fields.iter_mut().find(|known| known.name == name) else {
                self.fields.push(field);
                continue;
            };
            if known.schema != schema {
                self.unsupported.push(Diagnostic {
                    kind: DiagnosticKind::Conflict,
                    pointer: field.pointer.clone(),
                    message: format!("another member of `allOf` declares `{name}` too; this declaration is used"),
                });
            }
            *known = field;
        }
        self.required.extend(required.iter().map(String::as_str));
        if let Some(additional) = additional.filter(|additional| **additional != AdditionalProperties::Any(false)) {
            self.additional = Some((additional, format!("{pointer}/additionalProperties")));
        }
    }

    const fn is_bare(&self) -> bool {
        self.fields.is_empty()
    }
}

/// The types of a document and the classes that they need.
pub(super) struct Schemas<'a> {
    spec: &'a OpenAPI,
    /// The names of the classes, interfaces and enums in the namespace
    pub(super) scope: Scope,
    /// The class of a component and whether the schema accepts null
    components: BTreeMap<&'a str, (String, bool)>,
    /// The classes of the other schemas, by pointer and name
    classes: BTreeMap<(String, String), String>,
    /// The components without a class whose type is being written
    expanding: Vec<&'a str>,
    definitions: String,
    uses_uuid: bool,
    unsupported: Vec<Diagnostic>,
}

impl<'a> Schemas<'a> {
    /// Define the classes of the components.
    pub(super) fn new(spec: &'a OpenAPI) -> Self {
        let mut scope = Scope::new(Language::Php);
        scope.reserve(UUID_CLASS);
        let mut schemas = Self {
            spec,
            scope,
            components: BTreeMap::new(),
            classes: BTreeMap::new(),
            expanding: Vec::new(),
            definitions: String::new(),
            uses_uuid: false,
            unsupported: Vec::new(),
        };
        let named = move || {
            spec.components
                .iter()
                .flat_map(|components| &components.schemas)
                .filter_map(|(name, schema)| match schema {
                    ReferenceOr::Item(schema) => Some((name.as_str(), schema)),
                    ReferenceOr::Reference { .. } => None,
                })
        };
        for (name, schema) in named() {
            let (kind, nullable) = classify(spec, schema, &component_pointer(name));
            let has_class = match &kind {
                Kind::Enum(_) => true,
                Kind::Object(object) => {
                    !object.is_bare() || (object.additional.is_none() && object.unsupported.is_empty())
                }
                Kind::Type(_) | Kind::List(_) | Kind::Same(..) => false,
            };
            if has_class {
                let class = schemas.scope.claim(name, IdentifierKind::Type).to_string();
                schemas.components.insert(name, (class, nullable));
            }
        }
        for (name, schema) in named() {
            if let Some((class, _)) = schemas.components.get(name).cloned() {
                let pointer = component_pointer(name);
                let (kind, _) = classify(spec, schema, &pointer);
                schemas.report_ignored(schema, &kind, &pointer);
                schemas.define(&class, schema, kind);
            } else {
                // Its type is written where it is used. This reports what the type leaves out.
                schemas.component_type(name, schema);
            }
        }
        schemas
    }

    /// The definitions of the classes, and what the types leave out.
    pub(super) fn finish(self) -> (String, Vec<Diagnostic>) {
        let uuid = if self.uses_uuid { UUID_DEFINITION } else { "" };
        (format!("{uuid}{}", self.definitions), self.unsupported)
    }

    pub(super) fn report(&mut self, pointer: impl Into<String>, message: impl Into<String>) {
        self.push(unsupported(pointer, message));
    }

    /// Report the compositions beside the `type` of a scalar or a list, whose PHP type has no place
    /// for them.
    fn report_ignored(&mut self, schema: &Schema, kind: &Kind<'_>, pointer: &str) {
        let SchemaKind::Any(any) = &schema.schema_kind else {
            return;
        };
        let is_ignored = match kind {
            Kind::Enum(_) | Kind::List(_) => true,
            Kind::Type(php_type) => php_type.native != "mixed",
            Kind::Object(_) | Kind::Same(..) => false,
        };
        if !is_ignored {
            return;
        }
        let all_of = any
            .all_of
            .iter()
            .any(|member| !is_annotation(member))
            .then_some("allOf");
        for keyword in alternatives(any).chain(all_of) {
            self.push(not_carried(pointer, keyword));
        }
    }

    fn push(&mut self, diagnostic: Diagnostic) {
        if !self.unsupported.contains(&diagnostic) {
            self.unsupported.push(diagnostic);
        }
    }

    pub(super) fn type_of(&mut self, schema: &'a ReferenceOr<Schema>, place: &Place) -> PhpType {
        match schema {
            ReferenceOr::Item(schema) => self.schema_type(schema, place),
            ReferenceOr::Reference { reference } => self.reference_type(reference, place),
        }
    }

    fn type_of_boxed(&mut self, schema: &'a ReferenceOr<Box<Schema>>, place: &Place) -> PhpType {
        match schema {
            ReferenceOr::Item(schema) => self.schema_type(schema, place),
            ReferenceOr::Reference { reference } => self.reference_type(reference, place),
        }
    }

    fn reference_type(&mut self, reference: &'a str, place: &Place) -> PhpType {
        if let Some((name, schema)) = component(self.spec, reference) {
            return self.component_type(name, schema);
        }
        self.report(
            place.pointer.clone(),
            format!("`{reference}` is not a component schema, so the generated type accepts any value"),
        );
        PhpType::mixed()
    }

    fn component_type(&mut self, name: &'a str, schema: &'a Schema) -> PhpType {
        if let Some((class, nullable)) = self.components.get(name) {
            return PhpType::named(class).or_null(*nullable);
        }
        // A list or a map can contain itself. PHPDoc has no name for such a type.
        if self.expanding.contains(&name) {
            return PhpType::mixed();
        }
        self.expanding.push(name);
        let place = Place {
            pointer: component_pointer(name),
            name: name.to_owned(),
        };
        let php_type = self.schema_type(schema, &place);
        self.expanding.pop();
        php_type
    }

    fn schema_type(&mut self, schema: &'a Schema, place: &Place) -> PhpType {
        let (kind, nullable) = classify(self.spec, schema, &place.pointer);
        self.report_ignored(schema, &kind, &place.pointer);
        let php_type = match kind {
            Kind::Type(php_type) => {
                self.uses_uuid |= php_type.native == UUID_CLASS;
                php_type
            }
            Kind::List(items) => {
                let item = items.map_or_else(PhpType::mixed, |items| {
                    self.type_of_boxed(items, &place.child("items", "item"))
                });
                PhpType::new("array", format!("list<{}>", item.phpdoc()))
            }
            Kind::Same(schema, pointer) => {
                let name = place.name.clone();
                self.type_of(schema, &Place { pointer, name })
            }
            Kind::Object(object) if object.is_bare() => self.map_type(object, place),
            kind @ (Kind::Enum(_) | Kind::Object(_)) => PhpType::named(&self.inline_class(schema, kind, place)),
        };
        php_type.or_null(nullable)
    }

    /// The type of an object that names no properties.
    fn map_type(&mut self, object: Object<'a>, place: &Place) -> PhpType {
        let untyped = object.additional.is_none() && !object.unsupported.is_empty();
        for diagnostic in object.unsupported {
            self.push(diagnostic);
        }
        match object.additional {
            Some((AdditionalProperties::Schema(value), pointer)) => {
                let name = format!("{} value", place.name);
                let value = self.type_of(value, &Place { pointer, name });
                PhpType::new("array", format!("array<string, {}>", value.phpdoc()))
            }
            None if untyped => PhpType::mixed(),
            _ => PhpType::any_array(),
        }
    }

    fn inline_class(&mut self, schema: &'a Schema, kind: Kind<'a>, place: &Place) -> String {
        let key = (place.pointer.clone(), place.name.clone());
        if let Some(class) = self.classes.get(&key) {
            return class.clone();
        }
        let class = self.scope.claim(&place.name, IdentifierKind::Type).to_string();
        self.classes.insert(key, class.clone());
        self.define(&class, schema, kind);
        class
    }

    fn define(&mut self, class: &str, schema: &Schema, kind: Kind<'a>) {
        // The class has a name, so the types in it do not depend on where it is used.
        let expanding = std::mem::take(&mut self.expanding);
        let definition = match kind {
            Kind::Enum(values) => format!("enum {class}: string\n{{\n{}}}\n", enum_cases(&values)),
            Kind::Object(object) => {
                let body = self.constructor(class, object);
                format!("readonly class {class}\n{{\n{body}}}\n")
            }
            Kind::Type(_) | Kind::List(_) | Kind::Same(..) => String::new(),
        };
        self.expanding = expanding;
        let summary = schema
            .schema_data
            .description
            .clone()
            .unwrap_or_else(|| format!("{class} model"));
        self.definitions
            .push_str(&format!("{}\n{definition}\n", php::docstring(&summary, 0)));
    }

    /// A constructor that takes the required properties first, because PHP needs them there.
    fn constructor(&mut self, class: &str, object: Object<'a>) -> String {
        for diagnostic in object.unsupported {
            self.push(diagnostic);
        }
        if object.fields.is_empty() {
            return "    // Empty schema\n".to_owned();
        }
        if let Some((_, pointer)) = object.additional {
            self.report(
                pointer,
                format!("`{class}` has no place for properties that the schema does not name"),
            );
        }
        let mut names = Scope::new(Language::Php);
        let (mut required, mut optional) = (Vec::new(), Vec::new());
        for field in &object.fields {
            // The name depends only on where the property is declared. With `class` for an owner that
            // has no class of its own, a schema that contains itself would get a new name every time.
            let owner = field.owner.map_or(class, |owner| {
                self.components.get(owner).map_or(owner, |(class, _)| class.as_str())
            });
            let place = Place {
                pointer: field.pointer.clone(),
                name: format!("{owner} {}", field.name),
            };
            let is_required = object.required.contains(field.name);
            let php_type = self.type_of_boxed(field.schema, &place).or_null(!is_required);
            let name = names.claim(field.name, IdentifierKind::Variable).to_string();
            let doc = format!(
                "     * @param {} ${name}{}\n",
                php_type.phpdoc(),
                wire_note("JSON property", field.name, &name)
            );
            let hint = php_type.hint();
            if is_required {
                required.push((doc, format!("        public {hint} ${name}")));
            } else {
                optional.push((doc, format!("        public {hint} ${name} = null")));
            }
        }
        let (docs, properties): (Vec<_>, Vec<_>) = required.into_iter().chain(optional).unzip();
        format!(
            "    /**\n{}     */\n    public function __construct(\n{}\n    ) {{}}\n",
            docs.concat(),
            properties.join(",\n")
        )
    }
}

fn enum_cases(values: &[&str]) -> String {
    let mut names = Scope::new(Language::Php);
    let mut seen = BTreeSet::new();
    values
        .iter()
        // PHP refuses two cases with the same value.
        .filter(|value| seen.insert(**value))
        .map(|value| {
            let name = names.claim(value, IdentifierKind::Variant);
            format!("    case {name} = {};\n", php::string_literal(value))
        })
        .collect()
}

/// What `schema` becomes, and whether it accepts null.
fn classify<'a>(spec: &'a OpenAPI, schema: &'a Schema, pointer: &str) -> (Kind<'a>, bool) {
    let mut nullable = schema.schema_data.nullable;
    let kind = match &schema.schema_kind {
        SchemaKind::Type(Type::String(string)) => {
            nullable |= string.enumeration.contains(&None);
            string_kind(&string.format, string.enumeration.iter().flatten().map(String::as_str))
        }
        SchemaKind::Type(Type::Number(number)) => Kind::Type(PhpType::literals("float", &number.enumeration)),
        SchemaKind::Type(Type::Integer(integer)) => Kind::Type(PhpType::literals("int", &integer.enumeration)),
        SchemaKind::Type(Type::Boolean(_)) => Kind::Type(PhpType::named("bool")),
        SchemaKind::Type(Type::Array(array)) => Kind::List(array.items.as_ref()),
        SchemaKind::OneOf { one_of } => return union(one_of, &format!("{pointer}/oneOf"), nullable),
        SchemaKind::AnyOf { any_of } => return union(any_of, &format!("{pointer}/anyOf"), nullable),
        SchemaKind::Not { .. } => Kind::Type(PhpType::mixed()),
        SchemaKind::AllOf { all_of } => object_kind(spec, schema, all_of, pointer),
        SchemaKind::Type(Type::Object(_)) => object_kind(spec, schema, &[], pointer),
        SchemaKind::Any(any) => {
            nullable |= any.enumeration.contains(&serde_json::Value::Null);
            any_kind(spec, schema, any, pointer)
        }
    };
    (kind, nullable)
}

/// The kind of a schema whose keywords belong to several types, or to none.
fn any_kind<'a>(spec: &'a OpenAPI, schema: &'a Schema, any: &'a AnySchema, pointer: &str) -> Kind<'a> {
    let is_bare = any.properties.is_empty() && any.required.is_empty() && any.additional_properties.is_none();
    let has_union = !any.one_of.is_empty() || !any.any_of.is_empty() || any.not.is_some();
    // Only `allOf` alone can stand for one of its members.
    let members: &[_] = if is_bare && !has_union { &any.all_of } else { &[] };
    match any.typ.as_deref() {
        Some("string") => string_kind(
            &any.format.clone().into(),
            any.enumeration.iter().filter_map(serde_json::Value::as_str),
        ),
        Some("integer") => Kind::Type(PhpType::named("int")),
        Some("number") => Kind::Type(PhpType::named("float")),
        Some("boolean") => Kind::Type(PhpType::named("bool")),
        Some("array") => Kind::List(any.items.as_ref()),
        Some("object") => object_kind(spec, schema, members, pointer),
        None if any.enumeration.iter().any(serde_json::Value::is_string)
            && any.enumeration.iter().all(|value| value.is_string() || value.is_null()) =>
        {
            string_kind(
                &VariantOrUnknownOrEmpty::Empty,
                any.enumeration.iter().filter_map(serde_json::Value::as_str),
            )
        }
        None if !is_bare || !any.all_of.is_empty() => object_kind(spec, schema, members, pointer),
        _ => Kind::Type(PhpType::mixed()),
    }
}

fn string_kind<'a>(format: &VariantOrUnknownOrEmpty<StringFormat>, values: impl Iterator<Item = &'a str>) -> Kind<'a> {
    let values: Vec<_> = values.collect();
    if !values.is_empty() {
        return Kind::Enum(values);
    }
    Kind::Type(PhpType::named(match format {
        VariantOrUnknownOrEmpty::Item(StringFormat::Date | StringFormat::DateTime) => "\\DateTimeImmutable",
        VariantOrUnknownOrEmpty::Unknown(format) if format == "uuid" => UUID_CLASS,
        _ => "string",
    }))
}

/// The one member of `all_of` that says something, or an object with the properties of all of them.
fn object_kind<'a>(
    spec: &'a OpenAPI,
    schema: &'a Schema,
    all_of: &'a [ReferenceOr<Schema>],
    pointer: &str,
) -> Kind<'a> {
    let mut members = all_of.iter().enumerate().filter(|(_, member)| !is_annotation(member));
    if let (Some((index, member)), None) = (members.next(), members.next()) {
        return Kind::Same(member, format!("{pointer}/allOf/{index}"));
    }
    let mut object = Object::default();
    if object.collect(spec, schema, pointer, None, &mut BTreeSet::new()) {
        return Kind::Object(object);
    }
    Kind::Object(Object {
        unsupported: vec![unsupported(
            format!("{pointer}/allOf"),
            "the members of `allOf` are not all objects, so the generated type accepts any value",
        )],
        ..Object::default()
    })
}

/// The keywords of `any` that choose between schemas.
fn alternatives(any: &AnySchema) -> impl Iterator<Item = &'static str> {
    [
        ("oneOf", !any.one_of.is_empty()),
        ("anyOf", !any.any_of.is_empty()),
        ("not", any.not.is_some()),
    ]
    .into_iter()
    .filter_map(|(keyword, is_used)| is_used.then_some(keyword))
}

/// Whether a member of `allOf` only has texts.
fn is_annotation(member: &ReferenceOr<Schema>) -> bool {
    matches!(member, ReferenceOr::Item(Schema { schema_kind: SchemaKind::Any(any), .. }) if *any == AnySchema::default())
}

/// The type of the only member besides null. Another union accepts any value, which `openapi.rs`
/// reports.
fn union<'a>(members: &'a [ReferenceOr<Schema>], pointer: &str, nullable: bool) -> (Kind<'a>, bool) {
    let mut others = members.iter().enumerate().filter(|(_, member)| !is_null(member));
    let kind = match (others.next(), others.next()) {
        (Some((index, member)), None) => Kind::Same(member, format!("{pointer}/{index}")),
        _ => Kind::Type(PhpType::mixed()),
    };
    (kind, nullable || members.iter().any(is_null))
}

fn is_null(member: &ReferenceOr<Schema>) -> bool {
    matches!(member, ReferenceOr::Item(Schema { schema_kind: SchemaKind::Any(any), .. })
        if any.typ.as_deref() == Some("null"))
}

/// The component schema that `reference` names, after any references between components.
fn component<'a>(spec: &'a OpenAPI, reference: &str) -> Option<(&'a str, &'a Schema)> {
    let schemas = &spec.components.as_ref()?.schemas;
    let mut name = reference.strip_prefix(SCHEMAS)?;
    for _ in 0..=schemas.len() {
        match schemas.get_key_value(name)? {
            (name, ReferenceOr::Item(schema)) => return Some((name.as_str(), schema)),
            (_, ReferenceOr::Reference { reference }) => name = reference.strip_prefix(SCHEMAS)?,
        }
    }
    None
}

fn component_pointer(name: &str) -> String {
    format!("/components/schemas/{}", pointer_token(name))
}

fn not_carried(pointer: &str, keyword: &str) -> Diagnostic {
    unsupported(
        format!("{pointer}/{keyword}"),
        format!("the generated type does not carry this `{keyword}`"),
    )
}

fn unsupported(pointer: impl Into<String>, message: impl Into<String>) -> Diagnostic {
    Diagnostic {
        kind: DiagnosticKind::Unsupported,
        pointer: pointer.into(),
        message: message.into(),
    }
}
