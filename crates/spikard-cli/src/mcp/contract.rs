//! What a tool accepts and returns on the wire: arguments, results and failures.

use crate::operations::{ErrorCode, ErrorDocument, OperationError};
use rmcp::ErrorData;
use rmcp::handler::server::common::FromContextPart;
use rmcp::handler::server::tool::{IntoCallToolResult, ToolCallContext};
use rmcp::model::{CallToolResponse, CallToolResult, JsonObject};
use rmcp::schemars::generate::SchemaSettings;
use rmcp::schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::borrow::Cow;
use std::sync::Arc;

/// Why a tool call did not return the result of its operation.
#[derive(Debug)]
pub enum ToolError {
    /// The operation failed. The caller gets the [`ErrorDocument`] as the structured content of a tool
    /// result with `isError`.
    Operation(Value),
    /// The call itself is wrong, or the server cannot answer it. The caller gets a JSON-RPC error.
    Protocol(ErrorData),
}

impl From<&OperationError> for ToolError {
    /// Bad arguments become `invalid_params`, everything else a failed tool result. Both carry the document
    /// that the CLI prints with `--format json`.
    fn from(error: &OperationError) -> Self {
        let document = error.document();
        match serde_json::to_value(&document) {
            Ok(data) if document.error.code == ErrorCode::UsageError => {
                Self::Protocol(ErrorData::invalid_params(document.error.summary(), Some(data)))
            }
            Ok(data) => Self::Operation(data),
            // A path that is not UTF-8 has no JSON form.
            Err(_) => Self::Protocol(ErrorData::internal_error(document.error.summary(), None)),
        }
    }
}

impl IntoCallToolResult for ToolError {
    fn into_call_tool_result(self) -> Result<CallToolResponse, ErrorData> {
        match self {
            Self::Operation(document) => Ok(CallToolResult::structured_error(document).into()),
            Self::Protocol(error) => Err(error),
        }
    }
}

/// The arguments of a tool call.
///
/// This replaces the wrapper of the same name in rmcp, which reports arguments that do not match the schema
/// as plain text. The `#[tool]` macro finds the input schema by the name of this type.
#[derive(Debug)]
pub struct Parameters<T>(pub T);

impl<T: JsonSchema> JsonSchema for Parameters<T> {
    fn schema_name() -> Cow<'static, str> {
        T::schema_name()
    }

    fn json_schema(generator: &mut SchemaGenerator) -> Schema {
        T::json_schema(generator)
    }
}

impl<S, T: DeserializeOwned> FromContextPart<ToolCallContext<'_, S>> for Parameters<T> {
    fn from_context_part(context: &mut ToolCallContext<'_, S>) -> Result<Self, ErrorData> {
        parse_arguments(context.arguments.take().unwrap_or_default()).map(Self)
    }
}

fn parse_arguments<T: DeserializeOwned>(arguments: JsonObject) -> Result<T, ErrorData> {
    serde_json::from_value(Value::Object(arguments)).map_err(|error| {
        let document = OperationError::InvalidArguments(error).document();
        ErrorData::invalid_params(document.error.summary(), serde_json::to_value(&document).ok())
    })
}

/// Schema of the structured content of a tool: the result `T`, or the document of a failure.
///
/// Clients validate the structured content of a failed call as well, so a schema of the result alone would
/// make them reject the error report.
pub fn output_schema<T: JsonSchema>() -> Arc<JsonObject> {
    let mut generator = SchemaSettings::draft2020_12().for_serialize().into_generator();
    let alternatives = [
        generator.subschema_for::<T>(),
        generator.subschema_for::<ErrorDocument>(),
    ];
    let definitions = generator.take_definitions(true);

    let mut schema = JsonObject::new();
    schema.insert(
        "$schema".to_string(),
        json!("https://json-schema.org/draft/2020-12/schema"),
    );
    schema.insert("type".to_string(), json!("object"));
    schema.insert("anyOf".to_string(), json!(alternatives));
    schema.insert("$defs".to_string(), Value::Object(definitions));
    Arc::new(schema)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::{DtoStyle, GenerateOpenapiRequest, Language};
    use rmcp::model::ErrorCode as RpcErrorCode;

    #[test]
    fn bad_arguments_become_invalid_params() {
        let error = OperationError::UnsupportedDto {
            dto: DtoStyle::Zod,
            language: Language::Python,
        };
        let ToolError::Protocol(rpc) = ToolError::from(&error) else {
            panic!("a bad argument is not a result");
        };
        assert_eq!(rpc.code, RpcErrorCode::INVALID_PARAMS);
        assert_eq!(rpc.message, "DTO 'zod' is not supported for Python");
        assert_eq!(rpc.data.expect("structured error")["error"]["code"], "usage_error");
    }

    #[test]
    fn a_failed_operation_is_a_result_with_its_causes() {
        let cause = anyhow::anyhow!("no such file").context("Failed to read schema");
        let response = ToolError::from(&OperationError::Failed(cause))
            .into_call_tool_result()
            .expect("a failed operation is not a protocol error");
        let CallToolResponse::Complete(result) = response else {
            panic!("the call is complete");
        };
        assert_eq!(result.is_error, Some(true));
        let document = result.structured_content.expect("structured content");
        assert_eq!(document["error"]["code"], "internal_error");
        assert_eq!(document["error"]["causes"], json!(["no such file"]));
    }

    #[test]
    fn arguments_that_do_not_parse_carry_the_structured_error() {
        let Value::Object(arguments) = json!({ "schema": "api.yaml", "language": "cobol" }) else {
            panic!("arguments are an object");
        };
        let error = parse_arguments::<GenerateOpenapiRequest>(arguments).expect_err("cobol is not supported");
        assert_eq!(error.code, RpcErrorCode::INVALID_PARAMS);
        let report = &error.data.expect("structured error")["error"];
        assert_eq!(report["code"], "usage_error");
        let cause = report["causes"][0].as_str().expect("the cause");
        assert!(cause.contains("cobol") && cause.contains("python"), "{cause}");
    }
}
