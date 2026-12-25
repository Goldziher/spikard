//! MCP error conversion helpers.

use crate::operations::{ErrorCode, OperationError};
use rmcp::ErrorData;

/// Convert an operation error into an MCP error.
///
/// The message holds every cause. The data is the same error report that the CLI prints as JSON.
pub fn to_mcp_error(error: &OperationError) -> ErrorData {
    let report = error.report();
    let mut message = report.message.clone();
    for cause in &report.causes {
        message.push_str(": ");
        message.push_str(cause);
    }
    let data = serde_json::to_value(&report).ok();
    if report.code == ErrorCode::InternalError {
        ErrorData::internal_error(message, data)
    } else {
        ErrorData::invalid_params(message, data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::{DtoStyle, Language};
    use rmcp::model::ErrorCode as RpcErrorCode;

    #[test]
    fn invalid_requests_become_invalid_params() {
        let error = to_mcp_error(&OperationError::UnsupportedDto {
            dto: DtoStyle::Zod,
            language: Language::Python,
        });
        assert_eq!(error.code, RpcErrorCode::INVALID_PARAMS);
        assert_eq!(error.message, "DTO 'zod' is not supported for Python");
    }

    #[test]
    fn failures_keep_their_causes() {
        let cause = anyhow::anyhow!("no such file").context("Failed to read schema");
        let error = to_mcp_error(&OperationError::Failed(cause));
        assert_eq!(error.code, RpcErrorCode::INTERNAL_ERROR);
        assert_eq!(error.message, "Failed to read schema: no such file");
        let data = error.data.expect("structured error");
        assert_eq!(data["code"], "internal_error");
        assert_eq!(data["causes"], serde_json::json!(["no such file"]));
    }
}
