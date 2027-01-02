//! What a template reads.
//!
//! Every name is an [`Escaped`] identifier that is unique in its namespace. Every other string is spec
//! text, which the template has to escape.

pub(super) mod json_rpc;

use std::collections::{BTreeSet, HashMap};

use serde::Serialize;
use serde_json::{Map, Value};

use super::client::ClientView;
use super::order::Order;
use super::security::{Argument, Checks, Credential, Hook, Security};
use super::streams::{self, StreamView};
use super::{ARGUMENT_NAMES, FieldNames, File, Inputs, Limits, Part, Profile, schema, union};
use crate::escape::{Escaped, IdentifierKind, Language, Scope};
use crate::frontend::{DiagnosticKind, Diagnostics};
use crate::ir::{
    AdditionalProperties, Api, Constraints, Discriminator, Docs, EnumBase, Field, HttpMethod, MediaKind, MediaType,
    Operation, OperationBinding, Parameter, ParameterEncoding, ParameterLocation, ParameterStyle, Response,
    ResponseCondition, Schema, Shape, Type, TypeDef,
};

#[derive(Serialize)]
pub(super) struct View {
    title: String,
    version: String,
    style: &'static str,
    /// Dependencies first, as far as cycles allow.
    types: Vec<TypeView>,
    /// The types that are their own type in Rust, not another name for one.
    schema_types: Vec<Escaped>,
    operations: Vec<OperationView>,
    /// What the runtime needs from the application to check credentials.
    credentials: Vec<Credential>,
    /// The functions of the user that check credentials.
    hooks: Vec<Hook>,
    /// Whether the models decode a union that the validation library cannot.
    decodes: bool,
    client: ClientView,
    /// The message channels.
    streams: Vec<StreamView>,
    /// The part of the output to write.
    part: Part,
    /// What this part needs imports or helpers for: the kinds of expressions, `struct`, `limits` and
    /// `extra_properties`, and `status` for an operation that does not answer 200.
    uses: BTreeSet<&'static str>,
    #[serde(skip)]
    type_uses: BTreeSet<&'static str>,
    #[serde(skip)]
    operation_uses: BTreeSet<&'static str>,
}

#[derive(Serialize)]
struct TypeView {
    name: Escaped,
    /// `struct`, `enum`, `union` or `alias`.
    kind: &'static str,
    docs: Option<String>,
    /// Whether the type refers to itself.
    recursive: bool,
    /// The fields of a struct.
    fields: Vec<FieldView>,
    /// What a struct does with other properties: `ignore`, `keep` or `forbid`.
    others: &'static str,
    /// The type of the other properties, and the name for a field that holds them.
    extra: Option<Expression>,
    extra_name: Option<Escaped>,
    /// `string`, `integer`, `number`, `boolean` or `any`.
    base: &'static str,
    /// The values of an enum. Empty when the language cannot state them.
    values: Vec<ValueView>,
    /// The variants of a union.
    variants: Vec<VariantView>,
    /// The property whose value selects the variant.
    tag: Option<TagView>,
    /// The JSON Schema of a union that the models decode, because the validation library cannot.
    decoded: Option<String>,
    /// What an alias stands for.
    target: Option<Expression>,
}

#[derive(Serialize)]
struct FieldView {
    name: Escaped,
    wire: String,
    /// The name on the wire, when it is a single word.
    word: Option<Escaped>,
    /// Whether `name` differs from the name on the wire.
    renamed: bool,
    required: bool,
    ty: Expression,
    docs: Option<String>,
}

#[derive(Serialize)]
struct ValueView {
    name: Escaped,
    value: Value,
}

#[derive(Serialize)]
struct VariantView {
    name: Escaped,
    ty: Expression,
    /// The values of the tag that select this variant.
    tags: Vec<String>,
    /// Whether the variant on its own accepts other values of the tag.
    open: bool,
    /// Whether the type of the variant refers to itself.
    recursive: bool,
}

#[derive(Serialize)]
struct TagView {
    wire: String,
    /// The name on the wire, when it is a single word.
    word: Option<Escaped>,
}

/// A type in one position.
#[derive(Serialize)]
pub(super) struct Expression {
    /// `any`, `null`, `boolean`, `integer`, `number`, `string`, `uuid`, `date`, `date_time`, `bytes`,
    /// `literal`, `array`, `map` or `named`.
    pub(super) kind: &'static str,
    /// The format in the document, for a scalar.
    format: Option<String>,
    nullable: bool,
    /// The items of an array or the values of a map.
    item: Option<Box<Self>>,
    /// The name and the kind of a named type.
    name: Option<Escaped>,
    target: Option<&'static str>,
    /// Whether the named type is declared later.
    ahead: bool,
    /// Whether a value would contain itself without an indirection.
    infinite: bool,
    /// The value of a literal.
    value: Option<Value>,
    /// The JSON Schema limits to enforce here.
    limits: Map<String, Value>,
}

impl Expression {
    /// Whether its Rust type holds a type of `uuid` or `chrono`, for which the application cannot implement
    /// `spikard::Schema`. `aliases` are the names for types that do.
    fn is_foreign(&self, aliases: &BTreeSet<String>) -> bool {
        matches!(self.kind, "uuid" | "date" | "date_time")
            || self.item.as_ref().is_some_and(|item| item.is_foreign(aliases))
            || self.name.as_ref().is_some_and(|name| aliases.contains(name.as_str()))
    }

    /// Whether it refers to a type of the models.
    pub(super) fn names_model(&self) -> bool {
        self.name.is_some() || self.item.as_ref().is_some_and(|item| item.names_model())
    }

    /// Add its kind and those of its items, and `limits` if there are any.
    pub(super) fn collect_kinds(&self, kinds: &mut BTreeSet<&'static str>) {
        kinds.insert(self.kind);
        if !self.limits.is_empty() {
            kinds.insert("limits");
        }
        if let Some(item) = &self.item {
            item.collect_kinds(kinds);
        }
    }
}

#[derive(Serialize)]
pub(super) struct OperationView {
    name: Escaped,
    id: String,
    /// The method in lower case, or as a variant name in Rust.
    method: Option<Escaped>,
    path: String,
    docs: Option<String>,
    parameters: Vec<ParameterView>,
    /// Names for the types of all path and all query parameters.
    params_name: Escaped,
    query_name: Escaped,
    /// JSON Schema of the parameters, as JSON.
    parameter_schema: Option<String>,
    body: Option<BodyView>,
    response: Option<Expression>,
    /// Whether the response holds a type of another crate.
    response_foreign: bool,
    status: u16,
    pub(super) security: Checks,
}

#[derive(Serialize)]
struct ParameterView {
    name: Escaped,
    wire: String,
    word: Option<Escaped>,
    /// `path`, `query`, `header` or `cookie`.
    location: &'static str,
    required: bool,
    /// `None` when the runtime validates the parameters and the handler reads them from the request.
    ty: Option<Expression>,
    docs: Option<String>,
}

#[derive(Serialize)]
struct BodyView {
    required: bool,
    /// Whether the body is always present and a struct.
    is_struct: bool,
    ty: Expression,
    /// Whether the body holds a type of another crate.
    foreign: bool,
}

impl View {
    /// The view for `files`, or for the single file with everything when there are none.
    pub(super) fn new(api: &Api, profile: &Profile, files: &[File], diagnostics: &mut Diagnostics) -> Self {
        let order = Order::new(&api.types);
        let (mut type_names, names) = type_names(api, profile);
        let definitions = order.types();
        let mut builder = Builder {
            api,
            profile,
            order,
            names,
            uses: BTreeSet::new(),
            foreign_aliases: BTreeSet::new(),
            diagnostics,
        };
        let mut schema_types = Vec::new();
        let types = definitions
            .into_iter()
            .map(|definition| {
                let view = builder.definition(definition);
                match view.alias() {
                    // Dependencies come first, and an alias in a cycle is a type of its own.
                    Some(target) => {
                        if target.is_foreign(&builder.foreign_aliases) {
                            builder.foreign_aliases.insert(view.name.as_str().to_owned());
                        }
                    }
                    None => schema_types.push(view.name.clone()),
                }
                view
            })
            .collect();
        let type_uses = std::mem::take(&mut builder.uses);
        let mut security = Security::new(api, profile);
        let operations = builder.operations(&mut type_names, &mut security);
        let operation_uses = std::mem::take(&mut builder.uses);
        let client = if files.iter().any(|file| file.part == Part::Client) {
            builder.client(&operations)
        } else {
            ClientView::default()
        };
        let (credentials, hooks) = security.into_parts();
        let Builder { names, diagnostics, .. } = builder;
        let streams = streams::views(api, profile, &names, &mut type_names, diagnostics);
        Self {
            title: api.info.title.clone(),
            version: api.info.version.clone(),
            style: profile.style,
            decodes: type_uses.contains("decoded"),
            types,
            schema_types,
            operations,
            credentials,
            hooks,
            client,
            streams,
            part: Part::Sketch,
            uses: type_uses.union(&operation_uses).copied().collect(),
            type_uses,
            operation_uses,
        }
    }

    /// Select the part that the template writes next.
    pub(super) fn show(&mut self, part: Part) {
        self.part = part;
        self.uses = match part {
            Part::Module | Part::Client | Part::Tests => BTreeSet::new(),
            Part::Models => self.type_uses.clone(),
            Part::Routes | Part::Handlers => self.operation_uses.clone(),
            Part::Sketch => self.type_uses.union(&self.operation_uses).copied().collect(),
        };
    }
}

impl TypeView {
    /// The type that this is another name for, in Rust. The others are structs and enums of their own.
    fn alias(&self) -> Option<&Expression> {
        self.target.as_ref().filter(|target| {
            self.kind == "alias" && !self.recursive && target.limits.is_empty() && target.kind != "literal"
        })
    }
}

/// The names of the types of `api`, and the scope they are in.
fn type_names<'a>(api: &'a Api, profile: &Profile) -> (Scope, HashMap<&'a str, Escaped>) {
    let mut scope = Scope::new(profile.language);
    for name in profile.reserved_types {
        scope.reserve(name);
    }
    // Names follow the document, so that reordering the declarations does not change them.
    let names = api
        .types
        .keys()
        .map(|name| (name.as_str(), scope.claim(name, IdentifierKind::Type)))
        .collect();
    (scope, names)
}

/// Where an [`Expression`] is written.
#[derive(Clone, Copy)]
pub(super) struct Site<'a> {
    /// The type whose declaration contains it. `None` for a parameter or body.
    owner: Option<&'a TypeDef>,
    /// JSON Pointer for diagnostics.
    pointer: &'a str,
    /// Whether it is the whole type of a field or an alias, not nested in another one.
    declaration: bool,
    /// Whether the value is stored in place, not in a collection.
    held: bool,
}

impl<'a> Site<'a> {
    const fn field(owner: &'a TypeDef) -> Self {
        Self {
            owner: Some(owner),
            pointer: owner.pointer.as_str(),
            declaration: true,
            held: true,
        }
    }

    const fn variant(owner: &'a TypeDef) -> Self {
        Self {
            declaration: false,
            ..Self::field(owner)
        }
    }

    pub(super) const fn operation(pointer: &'a str) -> Self {
        Self {
            owner: None,
            pointer,
            declaration: false,
            held: true,
        }
    }

    const fn item(self) -> Self {
        Self {
            declaration: false,
            held: false,
            ..self
        }
    }
}

pub(super) struct Builder<'a, 'd> {
    pub(super) api: &'a Api,
    pub(super) profile: &'a Profile,
    order: Order<'a>,
    names: HashMap<&'a str, Escaped>,
    pub(super) uses: BTreeSet<&'static str>,
    /// The Rust aliases of types that hold a type of another crate.
    foreign_aliases: BTreeSet<String>,
    pub(super) diagnostics: &'d mut Diagnostics,
}

impl<'a> Builder<'a, '_> {
    pub(super) fn unsupported(&mut self, pointer: &str, message: impl Into<String>) {
        self.diagnostics.push(DiagnosticKind::Unsupported, pointer, message);
    }

    fn definition(&mut self, definition: &'a TypeDef) -> TypeView {
        let mut view = TypeView {
            name: self.type_name(&definition.name),
            kind: kind_of(&definition.shape),
            docs: documentation(&definition.facets.docs, definition.facets.default.as_ref()),
            recursive: self.order.is_recursive(&definition.name),
            fields: Vec::new(),
            others: "ignore",
            extra: None,
            extra_name: None,
            base: "any",
            values: Vec::new(),
            variants: Vec::new(),
            tag: None,
            decoded: None,
            target: None,
        };
        self.uses.insert(view.kind);
        match &definition.shape {
            Shape::Struct {
                fields,
                additional_properties,
                ..
            } => {
                let mut names = self.member_scope();
                view.fields = fields
                    .iter()
                    .map(|field| self.field(definition, field, &mut names))
                    .collect();
                self.other_properties(definition, additional_properties, &mut names, &mut view);
                self.expect_no_limits(&definition.facets.constraints, &definition.pointer);
            }
            Shape::Enum { base, values } => {
                self.enumeration(definition, *base, values, &mut view);
                self.expect_no_limits(&definition.facets.constraints, &definition.pointer);
            }
            Shape::Union {
                variants,
                discriminator,
                ..
            } => {
                self.union(definition, variants, discriminator.as_ref(), &mut view);
                self.expect_no_limits(&definition.facets.constraints, &definition.pointer);
            }
            Shape::Alias { target } => {
                let mut target = self.type_expression(target, Site::field(definition));
                self.limit(&mut target, &definition.facets.constraints, Site::field(definition));
                view.target = Some(target);
            }
        }
        view
    }

    fn type_name(&self, name: &str) -> Escaped {
        // The representation guarantees that every referenced type exists.
        self.names
            .get(name)
            .cloned()
            .unwrap_or_else(|| self.profile.language.identifier(name, IdentifierKind::Type))
    }

    fn field(&mut self, owner: &'a TypeDef, field: &'a Field, names: &mut Scope) -> FieldView {
        let name = match self.profile.fields {
            FieldNames::Convention => names.claim(&field.name, IdentifierKind::Variable),
            FieldNames::Wire => (!self.hides_type(&field.name))
                .then(|| names.claim_exact(&field.name, IdentifierKind::Variable))
                .flatten()
                .unwrap_or_else(|| {
                    self.unsupported(
                        &owner.pointer,
                        format!(
                            "the property `{}` was renamed, because its name is not a free identifier and the \
                             models cannot keep another name on the wire",
                            field.name
                        ),
                    );
                    names.claim(&field.name, IdentifierKind::Variable)
                }),
        };
        let facets = &field.schema.facets;
        FieldView {
            renamed: name.as_str().trim_start_matches("r#") != field.name,
            name,
            wire: field.name.clone(),
            word: self.profile.language.word(&field.name),
            required: field.required,
            ty: self.expression(&field.schema, Site::field(owner)),
            docs: documentation(&facets.docs, facets.default.as_ref()),
        }
    }

    /// Whether an attribute called `name` would hide a type that the annotations of its class use.
    fn hides_type(&self, name: &str) -> bool {
        self.profile.reserved_types.contains(&name) || self.names.values().any(|taken| taken.as_str() == name)
    }

    /// The names of a class or struct.
    fn member_scope(&self) -> Scope {
        let mut names = Scope::new(self.profile.language);
        for name in self.profile.reserved_fields {
            names.reserve(name);
        }
        names
    }

    fn other_properties(
        &mut self,
        definition: &'a TypeDef,
        policy: &'a AdditionalProperties,
        names: &mut Scope,
        view: &mut TypeView,
    ) {
        view.others = match policy {
            AdditionalProperties::Unspecified => "ignore",
            AdditionalProperties::Forbidden => {
                if self.profile.limits == Limits::None {
                    self.report_missing_limits();
                }
                "forbid"
            }
            AdditionalProperties::Allowed | AdditionalProperties::Typed { .. } if !self.profile.extra_properties => {
                self.unsupported(
                    &definition.pointer,
                    "the models do not keep properties that `properties` does not name",
                );
                "ignore"
            }
            AdditionalProperties::Allowed => "keep",
            AdditionalProperties::Typed { values } => {
                view.extra = Some(self.expression(values, Site::field(definition).item()));
                "keep"
            }
        };
        if view.others == "keep" {
            self.uses.insert("extra_properties");
            view.extra_name = Some(names.claim("additional_properties", IdentifierKind::Variable));
        }
    }

    fn enumeration(&mut self, definition: &TypeDef, base: EnumBase, values: &[Value], view: &mut TypeView) {
        view.base = match base {
            EnumBase::String => "string",
            EnumBase::Integer => "integer",
            EnumBase::Number => "number",
            EnumBase::Boolean => "boolean",
            EnumBase::Mixed => "any",
        };
        if !values.iter().all(self.profile.literal) {
            self.unsupported(&definition.pointer, "the values of this `enum` are not checked");
            return;
        }
        self.uses.insert("literal");
        let mut names = Scope::new(self.profile.language);
        view.values = values
            .iter()
            .map(|value| ValueView {
                name: names.claim(
                    &value.as_str().map_or_else(|| value.to_string(), str::to_owned),
                    IdentifierKind::Variant,
                ),
                value: value.clone(),
            })
            .collect();
    }

    fn union(
        &mut self,
        definition: &'a TypeDef,
        variants: &'a [Schema],
        discriminator: Option<&Discriminator>,
        view: &mut TypeView,
    ) {
        let mut tags = Vec::new();
        if let Some(discriminator) = discriminator {
            match union::tags(self.api, variants, discriminator) {
                Ok(found) => {
                    tags = found;
                    view.tag = Some(TagView {
                        wire: discriminator.property.clone(),
                        word: self.profile.language.word(&discriminator.property),
                    });
                }
                Err(reason) => self.unsupported(
                    &definition.pointer,
                    format!("the first variant that matches is used instead of the discriminator, because {reason}"),
                ),
            }
        }
        let mut found = Vec::new();
        let mut seen = BTreeSet::new();
        for variant in variants {
            self.json_kinds(&variant.ty, &mut seen, &mut found);
        }
        let ambiguous = (1..found.len()).any(|index| found[..index].contains(&found[index]));
        if ambiguous && !self.profile.any_union {
            let inlined = schema::component(self.api, definition);
            self.expect_complete(&inlined, &definition.pointer);
            view.decoded = Some(Value::Object(inlined.schema).to_string());
            self.uses.insert("decoded");
        }
        let mut names = Scope::new(self.profile.language);
        let mut tags = tags.into_iter();
        view.variants = variants
            .iter()
            .map(|variant| {
                let ty = self.expression(variant, Site::variant(definition));
                let tags = tags.next();
                VariantView {
                    name: names.claim(variant.type_name().unwrap_or(ty.kind), IdentifierKind::Variant),
                    ty,
                    open: tags.as_ref().is_some_and(|tags| !tags.declared),
                    tags: tags.map_or_default(|tags| tags.values),
                    recursive: self.is_recursive(&variant.ty),
                }
            })
            .collect();
    }

    fn expect_complete(&mut self, inlined: &schema::Inlined, pointer: &str) {
        if !inlined.complete {
            self.unsupported(
                pointer,
                "the types refer to each other too often to write out their JSON Schema, which accepts any value for \
                 the innermost ones",
            );
        }
    }

    /// The JSON types of the values of `ty`, once per variant. A named type counts once: a second
    /// reference to it adds no variant, and a cycle of unions ends.
    fn json_kinds(&self, ty: &'a Type, seen: &mut BTreeSet<&'a str>, kinds: &mut Vec<&'static str>) {
        let of_value = |value: &Value| match value {
            Value::Null => "null",
            Value::Bool(_) => "boolean",
            Value::Number(number) if number.is_f64() => "number",
            Value::Number(_) => "integer",
            Value::String(_) => "string",
            Value::Array(_) => "array",
            Value::Object(_) => "object",
        };
        match ty {
            Type::Any => kinds.push("any"),
            Type::Null => kinds.push("null"),
            Type::Boolean => kinds.push("boolean"),
            Type::Integer { .. } => kinds.push("integer"),
            Type::Number { .. } => kinds.push("number"),
            Type::String { .. } => kinds.push("string"),
            Type::Literal { value } => kinds.push(of_value(value)),
            Type::Array { .. } => kinds.push("array"),
            Type::Map { .. } => kinds.push("object"),
            Type::Named { name } if seen.insert(name) => {
                match self.api.types.get(name).map(|definition| &definition.shape) {
                    Some(Shape::Struct { .. }) => kinds.push("object"),
                    Some(Shape::Enum { values, .. }) => {
                        let distinct: BTreeSet<_> = values.iter().map(of_value).collect();
                        kinds.extend(distinct);
                    }
                    Some(Shape::Union { variants, .. }) => {
                        for variant in variants {
                            self.json_kinds(&variant.ty, seen, kinds);
                        }
                    }
                    Some(Shape::Alias { target }) => self.json_kinds(target, seen, kinds),
                    None => {}
                }
            }
            Type::Named { .. } => {}
        }
    }

    /// Whether a type or one it is an alias of refers to itself.
    fn is_recursive(&self, ty: &Type) -> bool {
        union::names(self.api, ty).any(|name| self.order.is_recursive(name))
    }

    fn is_object(&self, ty: &Type) -> bool {
        union::shape_of(self.api, ty).is_some_and(|shape| matches!(shape, Shape::Struct { .. }))
    }

    pub(super) fn expression(&mut self, schema: &'a Schema, site: Site<'_>) -> Expression {
        let mut expression = self.type_expression(&schema.ty, site);
        expression.nullable |= schema.facets.nullable;
        self.limit(&mut expression, &schema.facets.constraints, site);
        expression
    }

    fn type_expression(&mut self, ty: &'a Type, site: Site<'_>) -> Expression {
        let mut expression = Expression {
            kind: "any",
            format: None,
            nullable: false,
            item: None,
            name: None,
            target: None,
            ahead: false,
            infinite: false,
            value: None,
            limits: Map::new(),
        };
        match ty {
            Type::Any => {}
            Type::Null => expression.kind = "null",
            Type::Boolean => expression.kind = "boolean",
            Type::Integer { format } => {
                expression.kind = "integer";
                expression.format.clone_from(format);
            }
            Type::Number { format } => {
                expression.kind = "number";
                expression.format.clone_from(format);
            }
            Type::String { format } => {
                expression.kind = match format.as_deref() {
                    Some("uuid") => "uuid",
                    Some("date") => "date",
                    Some("date-time") => "date_time",
                    Some("byte") => "bytes",
                    _ => "string",
                };
                expression.format.clone_from(format);
            }
            Type::Literal { value } if (self.profile.literal)(value) => {
                expression.kind = "literal";
                expression.value = Some(value.clone());
                if self.profile.limits == Limits::Declaration && !site.declaration {
                    self.unsupported(site.pointer, "the value of this `const` is not checked");
                }
            }
            Type::Literal { .. } => self.unsupported(site.pointer, "the value of this `const` is not checked"),
            Type::Array { items } => {
                expression.kind = "array";
                expression.item = Some(Box::new(self.expression(items, site.item())));
            }
            Type::Map { values } => {
                expression.kind = "map";
                expression.item = Some(Box::new(self.expression(values, site.item())));
            }
            Type::Named { name } => self.reference(&mut expression, name, site),
        }
        self.uses.insert(expression.kind);
        expression
    }

    fn reference(&mut self, expression: &mut Expression, name: &str, site: Site<'_>) {
        let Some(definition) = self.api.types.get(name) else {
            return;
        };
        let is_struct = matches!(definition.shape, Shape::Struct { .. });
        let has_struct_owner = site
            .owner
            .is_some_and(|owner| matches!(owner.shape, Shape::Struct { .. }));
        if let Some(owner) = site.owner {
            expression.ahead = self.order.is_ahead(&owner.name, name);
            expression.infinite = site.held && self.order.is_infinite(&owner.name, name);
        }
        if expression.ahead && !is_struct && !has_struct_owner && !self.profile.lazy_references {
            self.unsupported(
                site.pointer,
                format!("a reference back to `{name}` accepts any value, because it is not declared yet"),
            );
            return;
        }
        expression.kind = "named";
        expression.name = Some(self.type_name(name));
        expression.target = Some(kind_of(&definition.shape));
        expression.nullable = union::is_nullable(self.api, &Type::Named { name: name.to_owned() });
    }

    /// Attach the constraints that the language enforces at `site` and report the others.
    fn limit(&mut self, expression: &mut Expression, constraints: &Constraints, site: Site<'_>) {
        let mut limits = schema::limits(constraints);
        if limits.is_empty() {
            return;
        }
        let enforced = match self.profile.limits {
            Limits::None => {
                self.report_missing_limits();
                return;
            }
            Limits::Declaration => site.declaration,
            Limits::Value => matches!(expression.kind, "integer" | "number" | "string" | "array"),
        };
        if !enforced {
            self.report_limits(&limits, site.pointer);
            return;
        }
        let mut lost = Map::new();
        for keyword in self.profile.unknown_keywords {
            lost.extend(limits.remove_entry(*keyword));
        }
        if let Some(pattern) = &constraints.pattern {
            if let Some(converted) = (self.profile.pattern)(pattern) {
                limits.insert("pattern".to_owned(), Value::String(converted));
            } else {
                lost.extend(limits.remove_entry("pattern"));
            }
        }
        if !lost.is_empty() {
            self.report_limits(&lost, site.pointer);
        }
        if !limits.is_empty() {
            self.uses.insert("limits");
        }
        expression.limits = limits;
    }

    fn expect_no_limits(&mut self, constraints: &Constraints, pointer: &str) {
        let limits = schema::limits(constraints);
        if self.profile.limits == Limits::None && !limits.is_empty() {
            self.report_missing_limits();
        } else if !limits.is_empty() {
            self.report_limits(&limits, pointer);
        }
    }

    fn report_limits(&mut self, limits: &Map<String, Value>, pointer: &str) {
        let mut keywords: Vec<_> = limits.keys().map(|keyword| format!("`{keyword}`")).collect();
        // The map is sorted only while no crate of the build makes `serde_json` preserve the order.
        keywords.sort_unstable();
        let keywords = keywords.join(", ");
        self.unsupported(pointer, format!("not enforced: {keywords}"));
    }

    /// Reported once for the document, because it is a property of the models.
    fn report_missing_limits(&mut self) {
        self.unsupported(
            "",
            format!(
                "{} models do not enforce limits such as `minLength`",
                self.profile.style
            ),
        );
    }

    fn operations(&mut self, type_names: &mut Scope, security: &mut Security<'a>) -> Vec<OperationView> {
        let mut functions = Scope::new(self.profile.language);
        for name in self.profile.reserved_functions {
            functions.reserve(name);
        }
        let api = self.api;
        api.operations
            .iter()
            .filter_map(|operation| match &operation.binding {
                OperationBinding::Http { method, path } if self.profile.support.methods.contains(method) => {
                    Some(self.operation(operation, *method, path, &mut functions, type_names, security))
                }
                _ => None,
            })
            .collect()
    }

    fn operation(
        &mut self,
        operation: &'a Operation,
        method: HttpMethod,
        path: &str,
        functions: &mut Scope,
        type_names: &mut Scope,
        security: &mut Security<'a>,
    ) -> OperationView {
        let mut path = path.to_owned();
        let (parameters, parameter_schema) = self.parameters(operation, &mut path);
        let response = success(&operation.responses);
        let name = functions.claim(&operation.id, IdentifierKind::Function);
        let arguments: Vec<_> = parameters
            .iter()
            .map(|parameter| Argument {
                name: parameter.name.clone(),
                wire: parameter.wire.clone(),
                location: parameter.location,
            })
            .collect();
        let security = security.checks(operation, &arguments, functions, self.diagnostics);
        self.uses.extend(security.uses());
        let status = response.map_or(200, |(status, _)| status);
        if status != 200 {
            self.uses.insert("status");
        }
        let body = self.body(operation, method);
        let response = response
            .and_then(|(_, response)| json(&response.content))
            .map(|(media_type, schema)| self.expression(schema, Site::operation(&media_type.pointer)));
        OperationView {
            name,
            security,
            id: operation.id.clone(),
            method: match self.profile.language {
                Language::Rust => Some(Language::Rust.identifier(method.as_str(), IdentifierKind::Variant)),
                language => language.word(&method.as_str().to_ascii_lowercase()),
            },
            path,
            docs: documentation(&operation.docs, None),
            parameters,
            params_name: type_names.claim(&format!("{} params", operation.id), IdentifierKind::Type),
            query_name: type_names.claim(&format!("{} query", operation.id), IdentifierKind::Type),
            parameter_schema,
            response_foreign: response
                .as_ref()
                .is_some_and(|response| response.is_foreign(&self.foreign_aliases)),
            body,
            response,
            status,
        }
    }

    fn body(&mut self, operation: &'a Operation, method: HttpMethod) -> Option<BodyView> {
        let body = operation.request_body.as_ref()?;
        let (media_type, schema) = json(&body.content)?;
        if self.profile.bodiless.contains(&method) {
            self.unsupported(
                &media_type.pointer,
                format!("the runtime does not pass the body of a `{method}` request to the handler"),
            );
            return None;
        }
        if self.profile.language == Language::Ruby && !self.is_object(&schema.ty) {
            self.unsupported(
                &media_type.pointer,
                "the runtime validates only a body that is a struct; the handler receives the decoded JSON",
            );
        }
        let ty = self.expression(schema, Site::operation(&media_type.pointer));
        let is_struct = body.required && !ty.nullable && self.is_object(&schema.ty);
        self.uses.insert("body");
        if ty.kind != "named" {
            self.uses.insert("inline_body");
        }
        if !is_struct {
            self.uses.insert("other_body");
        }
        Some(BodyView {
            required: body.required,
            is_struct,
            foreign: ty.is_foreign(&self.foreign_aliases),
            ty,
        })
    }

    /// The parameters a handler can receive, and their JSON Schema. Renames the placeholders of
    /// `path` to the names of the arguments.
    fn parameters(&mut self, operation: &'a Operation, path: &mut String) -> (Vec<ParameterView>, Option<String>) {
        let mut names = Scope::new(self.profile.language);
        for name in ARGUMENT_NAMES {
            names.reserve(name);
        }
        let validated = matches!(self.profile.inputs, Inputs::Request { validated: true });
        let mut views = Vec::new();
        let mut properties = Map::new();
        let mut required = Vec::new();
        for parameter in &operation.parameters {
            let name = self.check_encoding(parameter).and_then(|()| {
                if properties.contains_key(&parameter.name) {
                    return Err("another parameter has the same name".to_owned());
                }
                match self.profile.inputs {
                    Inputs::Request { .. } => Ok(names.claim(&parameter.name, IdentifierKind::Variable)),
                    Inputs::Arguments(argument) => argument(parameter, &mut names),
                }
            });
            let name = match name {
                Ok(name) => name,
                Err(reason) => {
                    self.unsupported(
                        &operation.pointer,
                        format!(
                            "the parameter `{}` is not available to the handler: {reason}",
                            parameter.name
                        ),
                    );
                    continue;
                }
            };
            let location = location(parameter.location);
            if location == "path" && matches!(self.profile.inputs, Inputs::Arguments(_)) {
                *path = path.replace(&format!("{{{}}}", parameter.name), &format!("{{{name}}}"));
            }
            let inlined = schema::inline(self.api, &parameter.schema);
            if validated {
                self.expect_complete(&inlined, &operation.pointer);
            }
            let mut property = inlined.schema;
            property.insert("source".to_owned(), Value::String(location.to_owned()));
            properties.insert(parameter.name.clone(), Value::Object(property));
            if parameter.required {
                required.push(Value::String(parameter.name.clone()));
            }
            self.uses.insert(location);
            views.push(ParameterView {
                name,
                word: self.profile.language.word(&parameter.name),
                wire: parameter.name.clone(),
                location,
                required: parameter.required,
                ty: (!validated).then(|| self.expression(&parameter.schema, Site::operation(&operation.pointer))),
                docs: documentation(&parameter.docs, parameter.schema.facets.default.as_ref()),
            });
        }
        let schema = (validated && !properties.is_empty()).then(|| {
            let members = [
                ("type", Value::String("object".to_owned())),
                ("properties", Value::Object(properties)),
                ("required", Value::Array(required)),
            ];
            Value::Object(
                members
                    .map(|(name, value)| (name.to_owned(), value))
                    .into_iter()
                    .collect(),
            )
            .to_string()
        });
        (views, schema)
    }

    /// The runtime reads a scalar anywhere and a repeated query parameter as an array.
    pub(super) fn check_encoding(&self, parameter: &Parameter) -> Result<(), String> {
        let (style, explode) = match &parameter.encoding {
            ParameterEncoding::Styled { style, explode, .. } => (*style, *explode),
            ParameterEncoding::Content { content_type } => {
                return Err(format!("the runtime does not decode `{content_type}` in a parameter"));
            }
            ParameterEncoding::Json => return Ok(()),
        };
        let readable = match self.layout(&parameter.schema.ty) {
            Layout::Scalar => matches!(style, ParameterStyle::Form | ParameterStyle::Simple),
            Layout::Array => parameter.location == ParameterLocation::Query && style == ParameterStyle::Form && explode,
            Layout::Object => false,
        };
        if readable {
            Ok(())
        } else {
            Err("the runtime does not decode its style".to_owned())
        }
    }

    fn layout(&self, ty: &Type) -> Layout {
        match ty {
            Type::Array { .. } => Layout::Array,
            Type::Map { .. } => Layout::Object,
            Type::Named { name } => match union::shape_of(self.api, ty) {
                Some(Shape::Struct { .. }) => Layout::Object,
                Some(Shape::Union { variants, .. }) if variants.iter().any(|variant| self.is_object(&variant.ty)) => {
                    Layout::Object
                }
                Some(_) => Layout::Scalar,
                None => match self.api.types.get(name).map(|definition| &definition.shape) {
                    Some(Shape::Alias {
                        target: target @ (Type::Array { .. } | Type::Map { .. }),
                    }) => self.layout(target),
                    _ => Layout::Scalar,
                },
            },
            _ => Layout::Scalar,
        }
    }
}

/// How many values a parameter is written as.
#[derive(Clone, Copy)]
enum Layout {
    Scalar,
    Array,
    Object,
}

const fn kind_of(shape: &Shape) -> &'static str {
    match shape {
        Shape::Struct { .. } => "struct",
        Shape::Enum { .. } => "enum",
        Shape::Union { .. } => "union",
        Shape::Alias { .. } => "alias",
    }
}

pub(super) const fn location(location: ParameterLocation) -> &'static str {
    match location {
        ParameterLocation::Path => "path",
        ParameterLocation::Query | ParameterLocation::RpcParams => "query",
        ParameterLocation::Header => "header",
        ParameterLocation::Cookie => "cookie",
    }
}

/// The first JSON body with a schema.
pub(super) fn json(content: &[MediaType]) -> Option<(&MediaType, &Schema)> {
    content
        .iter()
        .filter(|media_type| media_type.kind() == MediaKind::Json)
        .find_map(|media_type| Some((media_type, media_type.schema.as_ref()?)))
}

/// The response a handler normally gives: the first of 200, 201, any other 2xx and `2XX`.
fn success(responses: &[Response]) -> Option<(u16, &Response)> {
    responses
        .iter()
        .filter_map(|response| match response.condition {
            ResponseCondition::Status { code } if (200..300).contains(&code) => Some((code, response)),
            // After every code of the class.
            ResponseCondition::StatusClass { class: 2 } => Some((300, response)),
            _ => None,
        })
        .min_by_key(|(code, _)| *code)
        .map(|(code, response)| (if code == 300 { 200 } else { code }, response))
}

/// The documentation as paragraphs, or `None` if there is none.
pub(super) fn documentation(docs: &Docs, default: Option<&Value>) -> Option<String> {
    let mut paragraphs: Vec<String> = [&docs.title, &docs.summary, &docs.description]
        .into_iter()
        .flatten()
        .map(|text| text.trim().to_owned())
        .filter(|text| !text.is_empty())
        .collect();
    paragraphs.dedup();
    if let Some(default) = default {
        paragraphs.push(format!("Default: `{default}`."));
    }
    if docs.deprecated {
        paragraphs.push("Deprecated.".to_owned());
    }
    (!paragraphs.is_empty()).then(|| paragraphs.join("\n\n"))
}
