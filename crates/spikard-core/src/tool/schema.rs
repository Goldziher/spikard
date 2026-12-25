//! From the validators of a route to the schemas of its tool.

use super::ToolError;
use super::arguments::InputPlan;
use crate::router::Route;
use serde_json::Value;

/// Parameters that carry a configured API key.
#[derive(Debug, Clone, Copy)]
pub(super) struct Credentials<'a> {
    /// Header names in lower case, to compare with the lookup key of a parameter
    pub(super) headers: &'a [&'a str],
    /// Query parameter names, spelled as configured
    pub(super) query: &'a [&'a str],
}

/// The schema of the arguments, and the plan that maps them to a request.
#[derive(Debug)]
pub(super) struct ToolInput {
    pub(super) schema: Value,
    pub(super) plan: InputPlan,
}

/// The schema of the result.
#[derive(Debug)]
pub(super) struct ToolOutput {
    pub(super) schema: Value,
    /// Whether the schema of the route is under `result`
    pub(super) is_wrapped: bool,
}

/// Derive the input schema of `route`, whose method and path are `label`.
///
/// The parts come from `ParameterValidator::part_schema`, which has only the declared members. The keywords beside
/// `properties` that apply to every part, such as `$defs`, are in `ParameterValidator::schema`.
pub(super) fn input(
    route: &Route,
    label: &str,
    flatten: bool,
    credentials: Credentials<'_>,
) -> Result<ToolInput, ToolError> {
    todo!(
        "derive the input schema of {label} for {}: flatten {flatten}, without {credentials:?}",
        route.handler_name
    )
}

/// Derive the output schema of `route`, whose method and path are `label`. `None` without a response schema.
pub(super) fn output(route: &Route, label: &str) -> Result<Option<ToolOutput>, ToolError> {
    todo!("derive the output schema of {label} for {}", route.handler_name)
}
