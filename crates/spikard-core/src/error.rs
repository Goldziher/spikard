//! The error of building the types of this crate from data that an application describes them with.

/// Why a route, a method or a schema cannot be built.
///
/// # Example
///
/// ```
/// use spikard_core::{Error, Method};
///
/// let error = "FETCH".parse::<Method>().unwrap_err();
///
/// assert!(matches!(error, Error::UnknownMethod { ref method } if method == "FETCH"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum Error {
    /// The text is not an HTTP method.
    #[error("Unknown HTTP method: {method}")]
    UnknownMethod {
        /// The text
        method: String,
    },
    /// A JSON Schema is longer than the limit.
    #[error("Schema compilation failed: the schema is larger than {limit} bytes")]
    SchemaTooLarge {
        /// The limit in bytes
        limit: usize,
    },
    /// A JSON Schema cannot be compiled.
    #[error("Schema compilation failed: {reason}")]
    InvalidSchema {
        /// Why the schema is refused
        reason: String,
    },
    /// A JSON Schema cannot be written as JSON.
    #[error("Failed to serialize schema: {reason}")]
    SchemaSerialization {
        /// Why it cannot be written
        reason: String,
    },
    /// A parameter of a parameter schema does not say where its value comes from.
    #[error("Parameter '{parameter}' missing required 'source' field")]
    MissingParameterSource {
        /// Name of the parameter
        parameter: String,
    },
    /// A parameter of a parameter schema names a source that does not exist.
    #[error("Invalid source '{found}' for parameter '{parameter}' (expected: query, path, header, or cookie)")]
    InvalidParameterSource {
        /// Name of the parameter
        parameter: String,
        /// The source that the schema names
        found: String,
    },
    /// The JSON-RPC method of a route cannot be read.
    #[error("the JSON-RPC method of the route is not valid: {reason}")]
    InvalidJsonRpcMethod {
        /// Why it cannot be read
        reason: String,
    },
}
