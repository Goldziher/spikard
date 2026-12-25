//! The exception of a host language that ended a handler.

/// An exception raised in a host language, as a binding reports it.
///
/// It carries the type name of the exception to the request span. Neither field is sent to the client.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{type_name}: {message}")]
#[doc(hidden)]
#[cfg_attr(alef, alef(skip))]
pub struct HostException {
    /// Name of the exception type, for example `KeyError`
    pub type_name: String,
    /// Message of the exception
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_displays_the_type_before_the_message() {
        let exception = HostException {
            type_name: "KeyError".to_string(),
            message: "'username'".to_string(),
        };

        assert_eq!(exception.to_string(), "KeyError: 'username'");
    }
}
