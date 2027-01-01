//! The gRPC services that an application registers.

use super::{GrpcHandler, RpcMode};
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;
use std::sync::Arc;

/// A name that a [`GrpcService`] cannot use.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub enum GrpcServiceError {
    /// The name of the service is not valid in a `.proto` file.
    #[error("`{name}` is not a gRPC service name; write it with its package, such as `shop.v1.Orders`")]
    InvalidServiceName {
        /// The rejected name
        name: String,
    },
    /// The name of a method is not valid in a `.proto` file.
    #[error("`{name}` is not a method name of the gRPC service {service}")]
    InvalidMethodName {
        /// Name of the service
        service: String,
        /// The rejected name
        name: String,
    },
    /// The service has a method with this name already.
    #[error("the method `{name}` of the gRPC service {service} is registered twice")]
    DuplicateMethod {
        /// Name of the service
        service: String,
        /// Name of the method
        name: String,
    },
}

/// How a call of one method is answered.
#[derive(Clone)]
pub struct GrpcMethod {
    pub(crate) mode: RpcMode,
    pub(crate) handler: Arc<dyn GrpcHandler>,
}

/// A gRPC service with its methods.
///
/// [`RouterBuilder::grpc`](crate::RouterBuilder::grpc) adds it to an application.
///
/// # Example
///
/// ```
/// use spikard_http::grpc::{GrpcHandler, GrpcService, GrpcServiceError, RpcMode};
/// use std::sync::Arc;
///
/// fn orders(get: Arc<dyn GrpcHandler>, watch: Arc<dyn GrpcHandler>) -> Result<GrpcService, GrpcServiceError> {
///     GrpcService::new("shop.v1.Orders")?
///         .method("Get", RpcMode::Unary, get)?
///         .method("Watch", RpcMode::ServerStreaming, watch)
/// }
/// ```
#[derive(Clone)]
#[cfg_attr(alef, alef(skip))]
#[non_exhaustive]
pub struct GrpcService {
    name: String,
    methods: BTreeMap<String, GrpcMethod>,
}

impl GrpcService {
    /// Start a service without methods. `name` includes the package, as in the path of a call.
    ///
    /// # Errors
    ///
    /// Returns [`GrpcServiceError::InvalidServiceName`] when a part of the name is not an identifier.
    pub fn new(name: impl Into<String>) -> Result<Self, GrpcServiceError> {
        let name = name.into();
        if !name.split('.').all(is_identifier) {
            return Err(GrpcServiceError::InvalidServiceName { name });
        }
        Ok(Self {
            name,
            methods: BTreeMap::new(),
        })
    }

    /// Add a method. `mode` selects the function of `handler` that answers a call.
    ///
    /// # Errors
    ///
    /// Returns [`GrpcServiceError::InvalidMethodName`] when the name is not an identifier, and
    /// [`GrpcServiceError::DuplicateMethod`] when the service has a method with this name.
    pub fn method(
        mut self,
        name: impl Into<String>,
        mode: RpcMode,
        handler: Arc<dyn GrpcHandler>,
    ) -> Result<Self, GrpcServiceError> {
        let name = name.into();
        if !is_identifier(&name) {
            return Err(GrpcServiceError::InvalidMethodName {
                service: self.name,
                name,
            });
        }
        match self.methods.entry(name) {
            Entry::Occupied(entry) => {
                return Err(GrpcServiceError::DuplicateMethod {
                    service: self.name,
                    name: entry.key().clone(),
                });
            }
            Entry::Vacant(entry) => entry.insert(GrpcMethod { mode, handler }),
        };
        Ok(self)
    }

    /// The name of the service with its package.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn into_methods(self) -> BTreeMap<String, GrpcMethod> {
        self.methods
    }
}

impl fmt::Debug for GrpcService {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let methods: BTreeMap<_, _> = self.methods.iter().map(|(name, method)| (name, method.mode)).collect();
        formatter
            .debug_struct("GrpcService")
            .field("name", &self.name)
            .field("methods", &methods)
            .finish()
    }
}

/// Whether `text` is an identifier of the Protocol Buffers language.
fn is_identifier(text: &str) -> bool {
    text.starts_with(|first: char| first.is_ascii_alphabetic() || first == '_')
        && text
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_')
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::grpc::{GrpcHandlerResult, GrpcRequestData};
    use std::future::Future;
    use std::pin::Pin;

    struct Unused;

    impl GrpcHandler for Unused {
        fn call(&self, _request: GrpcRequestData) -> Pin<Box<dyn Future<Output = GrpcHandlerResult> + Send + '_>> {
            Box::pin(async { Err(tonic::Status::unimplemented("no test calls it")) })
        }

        fn service_name(&self) -> &'static str {
            "shop.v1.Orders"
        }
    }

    #[test]
    fn a_service_keeps_the_mode_of_each_method() {
        let service = GrpcService::new("shop.v1.Orders")
            .and_then(|service| service.method("Get", RpcMode::Unary, Arc::new(Unused)))
            .and_then(|service| service.method("Watch", RpcMode::ServerStreaming, Arc::new(Unused)))
            .expect("valid names");

        assert_eq!(service.name(), "shop.v1.Orders");
        let modes: Vec<_> = service
            .into_methods()
            .into_iter()
            .map(|(name, method)| (name, method.mode))
            .collect();
        assert_eq!(
            modes,
            [
                ("Get".to_string(), RpcMode::Unary),
                ("Watch".to_string(), RpcMode::ServerStreaming)
            ]
        );
    }

    #[test]
    fn a_service_name_has_identifiers_between_dots() {
        for name in ["Orders", "shop.v1.Orders", "_shop.Orders_2"] {
            assert_eq!(GrpcService::new(name).expect(name).name(), name);
        }
        for name in [
            "",
            ".",
            "shop.",
            ".Orders",
            "shop..Orders",
            "shop/Orders",
            "1shop.Orders",
            "shop.*",
        ] {
            assert_eq!(
                GrpcService::new(name).expect_err(name),
                GrpcServiceError::InvalidServiceName { name: name.to_string() }
            );
        }
    }

    #[test]
    fn a_method_name_is_one_identifier() {
        for name in ["", "*", "a.b", "Get/All"] {
            let service = GrpcService::new("shop.Orders").expect("a valid name");

            let error = service.method(name, RpcMode::Unary, Arc::new(Unused)).expect_err(name);

            assert_eq!(
                error,
                GrpcServiceError::InvalidMethodName {
                    service: "shop.Orders".to_string(),
                    name: name.to_string()
                }
            );
        }
    }

    #[test]
    fn a_method_is_registered_once() {
        let error = GrpcService::new("shop.Orders")
            .and_then(|service| service.method("Get", RpcMode::Unary, Arc::new(Unused)))
            .and_then(|service| service.method("Get", RpcMode::ServerStreaming, Arc::new(Unused)))
            .expect_err("the name is taken");

        assert_eq!(
            error.to_string(),
            "the method `Get` of the gRPC service shop.Orders is registered twice"
        );
    }
}
