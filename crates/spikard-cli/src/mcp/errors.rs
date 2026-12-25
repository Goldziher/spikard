//! MCP error conversion helpers.

use crate::operations::OperationError;
use rmcp::ErrorData;

/// Convert an operation error into an MCP error, with every cause in the message.
pub fn to_mcp_error(error: OperationError) -> ErrorData {
    let is_invalid_request = error.is_invalid_request();
    let message = format!("{:#}", anyhow::Error::from(error));
    if is_invalid_request {
        ErrorData::invalid_params(message, None)
    } else {
        ErrorData::internal_error(message, None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::{DtoStyle, Language};
    use rmcp::model::ErrorCode;

    #[test]
    fn invalid_requests_become_invalid_params() {
        let error = to_mcp_error(OperationError::UnsupportedDto {
            dto: DtoStyle::Zod,
            language: Language::Python,
        });
        assert_eq!(error.code, ErrorCode::INVALID_PARAMS);
        assert_eq!(error.message, "DTO 'zod' is not supported for Python");
    }

    #[test]
    fn failures_keep_their_causes() {
        let cause = anyhow::anyhow!("no such file").context("Failed to read schema");
        let error = to_mcp_error(OperationError::Failed(cause));
        assert_eq!(error.code, ErrorCode::INTERNAL_ERROR);
        assert_eq!(error.message, "Failed to read schema: no such file");
    }
}
