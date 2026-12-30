//! What the Rust GraphQL generator has to know about the whole schema: which fields need a `Box`, and
//! whether async-graphql can express the interfaces.

use crate::codegen::graphql::spec_parser::{GraphQLField, GraphQLSchema, GraphQLType, TypeKind};
use anyhow::{Result, bail};
use spikard_codegen::escape::{IdentifierKind, rust};
use std::collections::{BTreeMap, BTreeSet};

const BUILT_IN_SCALARS: [&str; 5] = ["String", "Int", "Float", "Boolean", "ID"];

pub(super) struct Layout<'a> {
    pub(super) schema: &'a GraphQLSchema,
    /// The owner and the name of each field whose type has a `Box` around it.
    boxed: BTreeSet<(&'a str, &'a str)>,
}

impl<'a> Layout<'a> {
    /// # Errors
    ///
    /// Returns an error if async-graphql cannot express an interface or a union of the schema.
    pub(super) fn new(schema: &'a GraphQLSchema) -> Result<Self> {
        let mut layout = Self {
            schema,
            boxed: BTreeSet::new(),
        };
        layout.box_recursive_fields();
        layout.box_interface_fields();
        layout.check()?;
        Ok(layout)
    }

    pub(super) fn is_built_in(name: &str) -> bool {
        BUILT_IN_SCALARS.contains(&name)
    }

    /// The types that the generated code declares, in the order of their names.
    pub(super) fn declared_types(&self) -> impl Iterator<Item = &'a GraphQLType> + use<'a> {
        self.schema
            .types
            .iter()
            .filter(|(name, _)| !Self::is_built_in(name))
            .map(|(_, definition)| definition)
    }

    pub(super) fn is_boxed(&self, owner: &str, field: &str) -> bool {
        self.boxed.contains(&(owner, field))
    }

    /// Whether an interface of the object type `owner` has the field.
    pub(super) fn is_interface_field(&self, owner: &str, field: &str) -> bool {
        self.interfaces().any(|interface| {
            interface.possible_types.iter().any(|name| name == owner)
                && interface.fields.iter().any(|candidate| candidate.name == field)
        })
    }

    /// Further options for the `graphql` attribute of an interface. async-graphql always applies a rule
    /// to the names of the arguments, so this selects one that leaves them as they are.
    pub(super) fn interface_options(&self, interface: &GraphQLType) -> Result<&'static str> {
        let names = || {
            let arguments = interface.fields.iter().flat_map(|field| &field.arguments);
            arguments.map(|argument| argument.name.as_str())
        };
        if names().all(is_stable_camel_case) {
            Ok("")
        } else if names().all(is_stable_snake_case) {
            Ok(", rename_args = \"snake_case\"")
        } else {
            bail!(
                "async-graphql cannot keep the argument names of the interface '{}': {}. Use only camelCase or only \
                 snake_case names",
                interface.name,
                names().collect::<Vec<_>>().join(", ")
            )
        }
    }

    fn interfaces(&self) -> impl Iterator<Item = &'a GraphQLType> + use<'a> {
        self.schema
            .types
            .values()
            .filter(|definition| definition.kind == TypeKind::Interface)
    }

    /// The fields of an object type, which can be a root type.
    fn fields(&self, name: &str) -> &'a [GraphQLField] {
        match (self.schema.types.get(name), name) {
            (Some(definition), _) => &definition.fields,
            (None, "Query") => &self.schema.queries,
            (None, "Mutation") => &self.schema.mutations,
            _ => &[],
        }
    }

    fn contains(&self, outer: &'a str, inner: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut open = vec![outer];
        while let Some(name) = open.pop() {
            if name == inner {
                return true;
            }
            if seen.insert(name)
                && let Some(definition) = self.schema.types.get(name)
            {
                open.extend(inline_values(definition).into_iter().map(|(_, value)| value));
            }
        }
        false
    }

    fn box_recursive_fields(&mut self) {
        for (owner, definition) in &self.schema.types {
            for (field, value) in inline_values(definition) {
                if let Some(field) = field
                    && self.contains(value, owner)
                {
                    self.boxed.insert((owner.as_str(), field));
                }
            }
        }
    }

    /// The enum of an interface has one type for a field, so all types that implement it need a `Box`
    /// when one of them does.
    fn box_interface_fields(&mut self) {
        loop {
            let before = self.boxed.len();
            for interface in self.interfaces() {
                for field in interface.fields.iter().filter(|field| !field.is_list) {
                    let owners: Vec<&'a str> = interface
                        .possible_types
                        .iter()
                        .map(String::as_str)
                        .filter(|name| {
                            let own = self.fields(name).iter().find(|own| own.name == field.name);
                            own.is_some_and(|own| own.type_name == field.type_name && !own.is_list)
                        })
                        .chain([interface.name.as_str()])
                        .collect();
                    if owners.iter().any(|owner| self.is_boxed(owner, &field.name)) {
                        self.boxed
                            .extend(owners.into_iter().map(|owner| (owner, field.name.as_str())));
                    }
                }
            }
            if self.boxed.len() == before {
                return;
            }
        }
    }

    /// GraphQL tells `userName` and `user_name` apart, but Rust gets one name from both.
    fn check_names(&self) -> Result<()> {
        for definition in self.schema.types.values() {
            let owner = definition.name.as_str();
            match definition.kind {
                TypeKind::Enum => {
                    let values = definition.enum_values.iter().map(|value| value.name.as_str());
                    check_distinct(owner, "values", IdentifierKind::Variant, values)?;
                }
                TypeKind::InputObject => {
                    let fields = definition.input_fields.iter().map(|field| field.name.as_str());
                    check_distinct(owner, "fields", IdentifierKind::Variable, fields)?;
                }
                // An interface without an object type becomes no Rust type, so its fields cannot collide. ~keep
                TypeKind::Interface if definition.possible_types.is_empty() => {}
                _ => check_field_names(owner, &definition.fields)?,
            }
        }
        check_field_names("Query", &self.schema.queries)?;
        check_field_names("Mutation", &self.schema.mutations)?;
        check_field_names("Subscription", &self.schema.subscriptions)
    }

    fn check(&self) -> Result<()> {
        self.check_names()?;
        for definition in self.schema.types.values() {
            let has_members = matches!(definition.kind, TypeKind::Interface | TypeKind::Union);
            let has_subscription = definition.possible_types.iter().any(|name| name == "Subscription");
            if has_members && has_subscription && !self.schema.types.contains_key("Subscription") {
                bail!(
                    "async-graphql cannot use the subscription root type as a member of '{}'",
                    definition.name
                );
            }
        }
        for interface in self.interfaces() {
            if interface.possible_types.is_empty() {
                self.check_unused(&interface.name)?;
            }
            for member in &interface.possible_types {
                for field in &interface.fields {
                    self.check_member_field(interface, member, field)?;
                }
            }
        }
        Ok(())
    }

    /// An interface without an object type becomes no Rust type, so no field can use it.
    fn check_unused(&self, interface: &str) -> Result<()> {
        let roots = [
            ("Query", &self.schema.queries),
            ("Mutation", &self.schema.mutations),
            ("Subscription", &self.schema.subscriptions),
        ];
        let types = self.schema.types.values();
        let owners = types
            .map(|definition| (definition.name.as_str(), &definition.fields))
            .chain(roots);
        for (owner, fields) in owners {
            if let Some(field) = fields.iter().find(|field| field.type_name == interface) {
                bail!(
                    "'{owner}.{}' returns the interface '{interface}', which no object type implements",
                    field.name
                );
            }
        }
        Ok(())
    }

    /// The enum of an interface calls the method of the member and converts the result with `Into`.
    fn check_member_field(&self, interface: &GraphQLType, member: &str, field: &GraphQLField) -> Result<()> {
        let place = format!("{member}.{}", field.name);
        let Some(own) = self.fields(member).iter().find(|own| own.name == field.name) else {
            bail!("'{place}' is missing, but '{member}' implements '{}'", interface.name);
        };
        let same_arguments = own.arguments.len() == field.arguments.len()
            && own.arguments.iter().zip(&field.arguments).all(|(own, argument)| {
                own.name == argument.name
                    && own.type_name == argument.type_name
                    && own.is_nullable == argument.is_nullable
                    && own.is_list == argument.is_list
                    && (!own.is_list || own.list_item_nullable == argument.list_item_nullable)
            });
        if !same_arguments {
            bail!(
                "async-graphql needs the same arguments in the same order for '{place}' as for '{}.{}'",
                interface.name,
                field.name
            );
        }

        let same_value = own.type_name == field.type_name
            && own.is_list == field.is_list
            && (!own.is_list || own.list_item_nullable == field.list_item_nullable);
        let is_member = self
            .schema
            .types
            .get(&field.type_name)
            .is_some_and(|definition| definition.possible_types.contains(&own.type_name));
        let becomes_member = is_member
            && !own.is_list
            && !field.is_list
            && !own.is_nullable
            && !field.is_nullable
            && !self.is_boxed(member, &own.name)
            && !self.is_boxed(&interface.name, &field.name);
        let fits = (same_value && (own.is_nullable == field.is_nullable || field.is_nullable)) || becomes_member;
        if !fits {
            bail!(
                "async-graphql cannot convert the type of '{place}' to the type of '{}.{}'. Give both fields the same \
                 type",
                interface.name,
                field.name
            );
        }
        Ok(())
    }
}

/// The types whose values are inside a value of the type itself, with the field that holds them. A
/// list and a resolver method keep their values elsewhere.
fn inline_values(definition: &GraphQLType) -> Vec<(Option<&str>, &str)> {
    let fields = definition
        .fields
        .iter()
        .filter(|field| !field.is_list && field.arguments.is_empty())
        .map(|field| (Some(field.name.as_str()), field.type_name.as_str()));
    let input_fields = definition
        .input_fields
        .iter()
        .filter(|field| !field.is_list)
        .map(|field| (Some(field.name.as_str()), field.type_name.as_str()));
    let members = definition.possible_types.iter().map(|name| (None, name.as_str()));
    match definition.kind {
        TypeKind::Object => fields.collect(),
        TypeKind::InputObject => input_fields.collect(),
        TypeKind::Interface | TypeKind::Union => members.collect(),
        _ => Vec::new(),
    }
}

/// Whether the camelCase rule of async-graphql keeps `name`. It removes underscores and starts a new
/// word after a digit.
fn is_stable_camel_case(name: &str) -> bool {
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(|character| character.is_ascii_alphanumeric())
        && !pairs(name).any(|(first, second)| first.is_ascii_digit() && second.is_ascii_lowercase())
}

/// Whether the `snake_case` rule of async-graphql keeps `name`. It puts an underscore before a digit that
/// has a lower case letter next to it.
fn is_stable_snake_case(name: &str) -> bool {
    let allowed = |character: char| character.is_ascii_lowercase() || character.is_ascii_digit() || character == '_';
    let digit_gets_underscore = name.char_indices().any(|(index, character)| {
        let previous = name[..index].chars().next_back();
        let next = name[index + character.len_utf8()..].chars().next();
        let beside_letter = [previous, next]
            .into_iter()
            .flatten()
            .any(|neighbour| neighbour.is_ascii_lowercase());
        character.is_ascii_digit() && previous != Some('_') && beside_letter
    });
    name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.chars().all(allowed)
        && !name.ends_with('_')
        && !name.contains("__")
        && !digit_gets_underscore
}

fn check_field_names(owner: &str, fields: &[GraphQLField]) -> Result<()> {
    let names = fields.iter().map(|field| field.name.as_str());
    check_distinct(owner, "fields", IdentifierKind::Variable, names)?;
    for field in fields {
        let arguments = field.arguments.iter().map(|argument| argument.name.as_str());
        let place = format!("{owner}.{}", field.name);
        check_distinct(&place, "arguments", IdentifierKind::Variable, arguments)?;
    }
    Ok(())
}

/// Fails when two of the `names` become the same Rust identifier.
fn check_distinct<'n>(
    owner: &str,
    members: &str,
    kind: IdentifierKind,
    names: impl Iterator<Item = &'n str>,
) -> Result<()> {
    let mut seen = BTreeMap::new();
    for name in names {
        let identifier = rust::identifier(name, kind).to_string();
        if let Some(other) = seen.insert(identifier.clone(), name) {
            bail!(
                "'{owner}' has the {members} '{other}' and '{name}', which are both `{identifier}` in Rust. Rename one \
                 of them in the schema"
            );
        }
    }
    Ok(())
}

fn pairs(name: &str) -> impl Iterator<Item = (char, char)> {
    name.chars().zip(name.chars().skip(1))
}

#[cfg(test)]
mod tests {
    use super::{is_stable_camel_case, is_stable_snake_case};

    #[test]
    fn argument_names_that_a_rename_rule_changes_are_recognised() {
        for (name, camel, snake) in [
            ("first", true, true),
            ("userId", true, false),
            ("userID", true, false),
            ("user_id", false, true),
            ("line2", true, false),
            ("line2a", false, false),
            ("line_2", false, true),
            ("line_22a", false, false),
            ("_id", false, false),
            ("id_", false, false),
            ("URL", false, false),
        ] {
            assert_eq!(is_stable_camel_case(name), camel, "{name}");
            assert_eq!(is_stable_snake_case(name), snake, "{name}");
        }
    }
}
