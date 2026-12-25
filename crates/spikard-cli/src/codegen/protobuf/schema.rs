//! What the generators read from a Protobuf schema.
//!
//! [`super::compiler`] builds it from the descriptors of the compiled `.proto` files. Maps are sorted
//! by name, so the order of the output does not depend on the input.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Parsed Protobuf schema representation
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProtobufSchema {
    /// Package name of the compiled file (e.g., "com.example.service")
    pub package: Option<String>,
    /// Messages by name. A nested message is an entry of its own.
    pub messages: BTreeMap<String, MessageDef>,
    /// Map of service names to their definitions
    pub services: BTreeMap<String, ServiceDef>,
    /// Enums by name. A nested enum is an entry of its own.
    pub enums: BTreeMap<String, EnumDef>,
    /// Names of all imported files, also of indirect imports
    pub imports: Vec<String>,
    /// Proto file syntax version (enforced to be "proto3")
    pub syntax: String,
    /// Schema description/comments
    pub description: Option<String>,
}

/// Protobuf message definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessageDef {
    /// Name without the package. `Inner` nested in `Outer` is `Outer_Inner`.
    pub name: String,
    /// Message fields in declaration order, without the entry messages of maps
    pub fields: Vec<FieldDef>,
    /// Message description from comments
    pub description: Option<String>,
}

/// Protobuf service definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceDef {
    /// Service name without the package
    pub name: String,
    /// Service name on the wire, with the package of the file that declares it
    pub full_name: String,
    /// Service methods/RPCs
    pub methods: Vec<MethodDef>,
    /// Service description from comments
    pub description: Option<String>,
}

/// Protobuf RPC method definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MethodDef {
    /// Method name
    pub name: String,
    /// Input message type name
    pub input_type: String,
    /// Output message type name
    pub output_type: String,
    /// Whether input is a stream
    pub input_streaming: bool,
    /// Whether output is a stream
    pub output_streaming: bool,
    /// Method description from comments
    pub description: Option<String>,
}

/// Protobuf field definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FieldDef {
    /// Field name
    pub name: String,
    /// Field number (1-536870911)
    pub number: u32,
    /// Field type
    pub field_type: ProtoType,
    /// Field label. A map has none.
    pub label: FieldLabel,
    /// Name of the `oneof` that the field is a member of
    pub oneof: Option<String>,
    /// Field description from comments
    pub description: Option<String>,
}

impl FieldDef {
    /// The description, and which `oneof` the field is a member of.
    #[must_use]
    pub fn documentation(&self) -> Option<String> {
        let Some(oneof) = &self.oneof else {
            return self.description.clone();
        };
        let membership = format!("Member of the oneof {oneof}: at most one member is set");
        Some(match &self.description {
            Some(description) => format!("{description} ({membership})"),
            None => membership,
        })
    }
}

/// Protocol Buffer field label
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum FieldLabel {
    /// No label: an unset scalar or enum reads as its default value
    None,
    /// Repeated field (becomes a list)
    Repeated,
    /// The field may be unset. Every member of a `oneof` is optional.
    Optional,
}

/// Protobuf enum definition
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumDef {
    /// Name without the package, formed like the name of a message
    pub name: String,
    /// Enum values
    pub values: Vec<EnumValue>,
    /// Enum description from comments
    pub description: Option<String>,
}

/// Protobuf enum value
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumValue {
    /// Value name
    pub name: String,
    /// Numeric value
    pub number: i32,
    /// Value description from comments
    pub description: Option<String>,
}

/// Protocol Buffer type enumeration
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProtoType {
    Double,
    Float,
    Int32,
    Int64,
    Uint32,
    Uint64,
    Sint32,
    Sint64,
    Fixed32,
    Fixed64,
    Sfixed32,
    Sfixed64,
    Bool,
    String,
    Bytes,
    /// Name of an entry of [`ProtobufSchema::messages`]
    Message(String),
    /// Name of an entry of [`ProtobufSchema::enums`]
    Enum(String),
    /// Types of the keys and of the values
    Map(Box<Self>, Box<Self>),
}

impl ProtoType {
    /// Get the string representation of a proto type
    #[must_use]
    pub fn as_str(&self) -> String {
        match self {
            Self::Double => "double".to_string(),
            Self::Float => "float".to_string(),
            Self::Int32 => "int32".to_string(),
            Self::Int64 => "int64".to_string(),
            Self::Uint32 => "uint32".to_string(),
            Self::Uint64 => "uint64".to_string(),
            Self::Sint32 => "sint32".to_string(),
            Self::Sint64 => "sint64".to_string(),
            Self::Fixed32 => "fixed32".to_string(),
            Self::Fixed64 => "fixed64".to_string(),
            Self::Sfixed32 => "sfixed32".to_string(),
            Self::Sfixed64 => "sfixed64".to_string(),
            Self::Bool => "bool".to_string(),
            Self::String => "string".to_string(),
            Self::Bytes => "bytes".to_string(),
            Self::Message(name) => name.clone(),
            Self::Enum(name) => name.clone(),
            Self::Map(key, value) => format!("map<{}, {}>", key.as_str(), value.as_str()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_proto_type_as_str() {
        assert_eq!(ProtoType::Double.as_str(), "double");
        assert_eq!(ProtoType::String.as_str(), "string");
        assert_eq!(ProtoType::Message("User".to_string()).as_str(), "User");
        let map = ProtoType::Map(
            Box::new(ProtoType::String),
            Box::new(ProtoType::Message("User".to_string())),
        );
        assert_eq!(map.as_str(), "map<string, User>");
    }

    #[test]
    fn the_documentation_of_a_field_names_its_oneof() {
        let mut field = FieldDef {
            name: "email".to_string(),
            number: 1,
            field_type: ProtoType::String,
            label: FieldLabel::None,
            oneof: None,
            description: None,
        };
        assert_eq!(field.documentation(), None);

        field.oneof = Some("contact".to_string());
        assert_eq!(
            field.documentation().as_deref(),
            Some("Member of the oneof contact: at most one member is set")
        );

        field.description = Some("Work address".to_string());
        assert_eq!(
            field.documentation().as_deref(),
            Some("Work address (Member of the oneof contact: at most one member is set)")
        );
    }
}
