#![allow(clippy::pedantic, clippy::nursery, clippy::all)]
//! Ensure documented Rust DI snippet stays compiling.

doc_comment::doctest!("../../../docs/snippets/rust/dependency_injection.md");
