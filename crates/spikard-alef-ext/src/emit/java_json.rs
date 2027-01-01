//! JSON parameters of the Java `RouteBuilder`.
//!
//! The C library takes each of them as a pointer to JSON text. alef types them as `Object` and passes
//! the Java reference to the native call, which therefore throws for every value.

use super::rewrite::replace_exactly;
use alef::core::backend::GeneratedFile;
use anyhow::Result;
use std::path::Path;

const ROUTE_BUILDER: &str = "packages/java/src/main/java/dev/spikard/RouteBuilder.java";

/// Each method of `RouteBuilder` that takes a JSON document, with the name of its parameter.
const JSON_METHODS: [(&str, &str); 5] = [
    ("requestSchemaJson", "schema"),
    ("responseSchemaJson", "schema"),
    ("paramsSchemaJson", "schema"),
    ("fileParamsJson", "schema"),
    ("openrpcSpec", "spec"),
];

/// The signature alef gives a JSON method.
fn signature(method: &str, parameter: &str) -> String {
    format!("    public RouteBuilder {method}(final Object {parameter}) throws SpikardRsException {{\n")
}

/// The public method, which copies the value into native memory, followed by the signature that turns
/// the body alef generated into its private counterpart.
fn replacement(method: &str, parameter: &str) -> String {
    format!(
        "{}        java.util.Objects.requireNonNull({parameter}, \"{parameter} must not be null\");
        try (java.lang.foreign.Arena arena = java.lang.foreign.Arena.ofConfined()) {{
            return {method}Native(JsonArgument.allocate(arena, {parameter}, \"{method}\", \"{parameter}\"));
        }}
    }}

    private RouteBuilder {method}Native(final MemorySegment {parameter}) throws SpikardRsException {{
",
        signature(method, parameter)
    )
}

/// Let the JSON methods of `RouteBuilder` take JSON text or a value that Jackson can serialize.
///
/// `JsonArgument.java`, which is hand-written, does the conversion.
///
/// # Errors
///
/// Returns an error if alef did not generate one of the methods in the known form.
pub fn accept_json_values(files: &mut [GeneratedFile]) -> Result<()> {
    for (method, parameter) in JSON_METHODS {
        replace_exactly(
            files,
            Path::new(ROUTE_BUILDER),
            &signature(method, parameter),
            &replacement(method, parameter),
            1,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{JSON_METHODS, ROUTE_BUILDER, accept_json_values, signature};
    use alef::core::backend::GeneratedFile;
    use std::path::PathBuf;

    fn route_builder(content: String) -> [GeneratedFile; 1] {
        [GeneratedFile {
            path: PathBuf::from(ROUTE_BUILDER),
            content,
            generated_header: true,
        }]
    }

    fn generated() -> String {
        JSON_METHODS
            .into_iter()
            .map(|(method, parameter)| signature(method, parameter) + &format!("        body({parameter});\n    }}\n"))
            .collect()
    }

    #[test]
    fn the_native_call_gets_the_text_in_native_memory() {
        let mut files = route_builder(generated());
        accept_json_values(&mut files).unwrap();
        for (method, parameter) in JSON_METHODS {
            let content = &files[0].content;
            assert!(content.contains(&format!(
                "return {method}Native(JsonArgument.allocate(arena, {parameter}, \"{method}\", \"{parameter}\"));"
            )));
            assert!(content.contains(&format!(
                "private RouteBuilder {method}Native(final MemorySegment {parameter}) throws SpikardRsException {{\n        body({parameter});"
            )));
        }
    }

    #[test]
    fn another_form_of_a_method_is_an_error() {
        let mut files = route_builder(generated().replace("openrpcSpec(final Object", "openrpcSpec(final String"));
        assert!(accept_json_values(&mut files).is_err());
    }

    #[test]
    fn every_generated_method_with_an_object_parameter_is_covered() {
        const COMMITTED: &str = include_str!("../../../../packages/java/src/main/java/dev/spikard/RouteBuilder.java");
        for (method, parameter) in JSON_METHODS {
            assert_eq!(COMMITTED.matches(&signature(method, parameter)).count(), 1, "{method}");
        }
        assert_eq!(
            COMMITTED
                .lines()
                .filter(|line| line.starts_with("    public ") && line.contains("(final Object "))
                .filter(|line| !line.contains(" equals("))
                .count(),
            JSON_METHODS.len()
        );
    }
}
