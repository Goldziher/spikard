//! Starts every example as its own process and checks its responses.

#[path = "../asyncapi/test.rs"]
mod asyncapi;
#[path = "../auth/test.rs"]
mod auth;
#[path = "../background/test.rs"]
mod background;
#[path = "../dependency-injection/test.rs"]
mod dependency_injection;
#[path = "../error-handling/test.rs"]
mod error_handling;
#[path = "../grpc/test.rs"]
mod grpc;
#[path = "../hello-world/test.rs"]
mod hello_world;
#[path = "../lifecycle-hooks/test.rs"]
mod lifecycle_hooks;
#[path = "../openapi/test.rs"]
mod openapi;
#[path = "../sse/test.rs"]
mod sse;
mod support;
#[path = "../testing/test.rs"]
mod testing;
#[path = "../validation/test.rs"]
mod validation;
#[path = "../websocket/test.rs"]
mod websocket;
