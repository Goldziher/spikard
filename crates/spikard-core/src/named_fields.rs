//! Puts the name of the configuration type into the error for an unknown field, which serde leaves out.

use serde::de::Error;

/// Prefix `type_name` to the error for an unknown field. Every other error is returned unchanged.
// ~keep A named error no longer starts with "unknown field", so a type that contains the failing one adds no second name.
pub fn name_the_type<E: Error>(error: E, type_name: &str) -> E {
    let message = error.to_string();
    if message.starts_with("unknown field ") {
        E::custom(format_args!("{type_name}: {message}"))
    } else {
        error
    }
}

/// Implement `Serialize` and `Deserialize` for types that derive both with `#[serde(remote = "Self")]`, so that the
/// error for an unknown field names the type.
// ~keep `remote = "Self"` makes the derives emit inherent functions, which `Self::` picks over the trait methods here.
#[doc(hidden)]
#[macro_export]
macro_rules! name_unknown_fields {
    ($type:ident) => {
        impl<'de> ::serde::Deserialize<'de> for $type {
            fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> ::core::result::Result<Self, D::Error> {
                Self::deserialize(deserializer).map_err(|error| $crate::name_the_type(error, stringify!($type)))
            }
        }

        impl ::serde::Serialize for $type {
            fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> ::core::result::Result<S::Ok, S::Error> {
                Self::serialize(self, serializer)
            }
        }
    };
}
