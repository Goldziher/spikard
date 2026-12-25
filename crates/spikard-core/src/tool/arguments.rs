//! From the arguments of a tool call to the parts of a request.

use super::ToolRequest;
use crate::parameters::ParameterSource;
use crate::problem::ProblemFieldError;
use serde_json::Value;
use std::collections::BTreeSet;

/// How the arguments of one tool map to a request. [`super::schema::input`] builds it with the schema, so both accept
/// the same names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum InputPlan {
    /// One property for each part: `path`, `query`, `headers` and `body`.
    Nested {
        parameters: Vec<PlannedParameter>,
        has_body: bool,
    },
    /// The members of every part in one object.
    Flattened {
        parameters: Vec<PlannedParameter>,
        /// `None` if the route has no request schema. Otherwise the request always has a body, `{}` at least
        body: Option<FlattenedBody>,
    },
}

/// A parameter that the tool shows. A credential or a header of the transport is not in the plan, so an argument with
/// its name is unknown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PlannedParameter {
    /// Path, query or header; never a cookie
    pub(super) source: ParameterSource,
    /// Name of the property in the arguments
    pub(super) name: String,
    /// Name in the request: `x-token` for the header property `x_token`, otherwise the same as `name`
    pub(super) key: String,
    pub(super) kind: ParameterKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ParameterKind {
    Scalar(ScalarKind),
    /// A query parameter that is repeated for each item
    Array(ScalarKind),
}

/// The JSON type that the parameter validator reads a string as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ScalarKind {
    /// Also every parameter that the tool schema narrows to a string
    String,
    Integer,
    Number,
    Boolean,
}

/// The members of a body whose properties are beside the parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FlattenedBody {
    pub(super) members: BTreeSet<String>,
    /// Whether the tool schema allows a name that no part declares. Such an argument is a member of the body
    pub(super) is_open: bool,
}

/// Map `arguments` to a request. Absent arguments are an empty object.
///
/// Returns every argument that no HTTP request can express. A missing value, a bound, a format and the content of the
/// body are left to the validators of the route.
pub(super) fn map(plan: &InputPlan, arguments: Option<Value>) -> Result<ToolRequest, Vec<ProblemFieldError>> {
    todo!("map {arguments:?} with {plan:?}")
}
