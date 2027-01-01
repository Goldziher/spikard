//! The project root that an MCP client names.
//!
//! A server of revision 2026-07-28 sends no requests. It answers a tool call with an `InputRequiredResult` that
//! asks for the roots, and the client repeats the call with them.

use super::contract::ToolError;
use crate::operations::OperationError;
use crate::workspace::{Workspace, WorkspaceError};
use rmcp::model::{ClientCapabilities, ErrorData, InputRequest, InputRequests, InputRequiredResult, InputResponses};
#[allow(
    deprecated,
    reason = "SEP-2577 deprecates roots, and clients still use them to name the project"
)]
use rmcp::model::{ListRootsRequest, ListRootsResult};
use std::path::PathBuf;

/// Key of the request for the roots among the input requests of a result.
const ROOTS_REQUEST: &str = "roots";

/// What the client told about the project root so far.
#[derive(Debug)]
pub enum ClientRoot {
    /// It named a usable directory.
    Named(Workspace),
    /// It has to be asked: this is the result of the call.
    Ask(InputRequiredResult),
}

/// Use the first root of the client that is a directory on this machine, or ask for the roots.
///
/// # Errors
///
/// Returns an error if the client does not support roots or names no usable directory, or if its answer is not a
/// list of roots. There is no fallback to the working directory, which belongs to whatever started the server.
#[allow(
    deprecated,
    reason = "SEP-2577 deprecates roots, and clients still use them to name the project"
)]
pub fn workspace_of_client(
    responses: Option<&InputResponses>,
    capabilities: Option<&ClientCapabilities>,
) -> Result<ClientRoot, ToolError> {
    let no_root = || {
        ToolError::from(&OperationError::from(WorkspaceError::NoProjectRoot {
            start: std::env::current_dir().unwrap_or_default(),
        }))
    };
    if !capabilities.is_some_and(|client| client.roots.is_some()) {
        return Err(no_root());
    }
    let Some(response) = responses.and_then(|responses| responses.get(ROOTS_REQUEST)) else {
        let requests = InputRequests::from([(
            ROOTS_REQUEST.to_string(),
            InputRequest::ListRoots(ListRootsRequest::default()),
        )]);
        return Ok(ClientRoot::Ask(InputRequiredResult::from_input_requests(requests)));
    };
    let listed: ListRootsResult = serde_json::from_value(response.clone()).map_err(|error| {
        ToolError::Protocol(ErrorData::invalid_params(
            format!("the input response '{ROOTS_REQUEST}' is not a list of roots: {error}"),
            None,
        ))
    })?;
    listed
        .roots
        .iter()
        .filter_map(|root| path_of_file_uri(&root.uri))
        .find_map(|path| Workspace::at(&path).ok())
        .map(ClientRoot::Named)
        .ok_or_else(no_root)
}

/// Path of a `file` URI on this machine, or `None` for any other URI.
fn path_of_file_uri(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let path = rest.strip_prefix("localhost").unwrap_or(rest);
    if !path.starts_with('/') {
        return None;
    }
    let path = percent_decode(path)?;
    // `file:///C:/project` names the drive `C:`, not a directory below `/`.
    let is_drive = cfg!(windows) && path.as_bytes().get(2) == Some(&b':');
    Some(PathBuf::from(if is_drive { &path[1..] } else { &path }))
}

fn percent_decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let Some((&byte, tail)) = rest.split_first() {
        if byte == b'%' {
            let digits = std::str::from_utf8(tail.get(..2)?).ok()?;
            bytes.push(u8::from_str_radix(digits, 16).ok()?);
            rest = &tail[2..];
        } else {
            bytes.push(byte);
            rest = tail;
        }
    }
    String::from_utf8(bytes).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_roots() -> ClientCapabilities {
        serde_json::from_value(serde_json::json!({ "roots": {} })).expect("capabilities")
    }

    fn answer(response: serde_json::Value) -> InputResponses {
        InputResponses::from([(ROOTS_REQUEST.to_string(), response)])
    }

    #[test]
    fn a_client_with_roots_is_asked_for_them() {
        let asked = workspace_of_client(None, Some(&with_roots())).expect("a request");

        let ClientRoot::Ask(result) = asked else {
            panic!("{asked:?}");
        };
        let wire = serde_json::to_value(result).expect("a result");
        assert_eq!(wire["resultType"], "input_required", "{wire}");
        assert_eq!(wire["inputRequests"][ROOTS_REQUEST]["method"], "roots/list", "{wire}");
    }

    #[test]
    fn an_answer_that_is_no_list_of_roots_is_a_protocol_error() {
        let responses = answer(serde_json::json!({ "action": "accept" }));

        let error = workspace_of_client(Some(&responses), Some(&with_roots())).expect_err("not a list");

        assert!(
            matches!(&error, ToolError::Protocol(error) if error.code == rmcp::model::ErrorCode::INVALID_PARAMS),
            "{error:?}"
        );
    }

    #[test]
    fn a_client_without_roots_is_not_asked() {
        let error = workspace_of_client(None, Some(&ClientCapabilities::default())).expect_err("no root");

        assert!(
            matches!(&error, ToolError::Operation(document) if document["error"]["code"] == "no_project_root"),
            "{error:?}"
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_uris_become_paths() {
        for (uri, path) in [
            ("file:///home/me/my%20api", Some("/home/me/my api")),
            ("file://localhost/srv", Some("/srv")),
            ("file://server/share", None),
            ("https://example.com/", None),
            ("file:///bad%2", None),
        ] {
            assert_eq!(path_of_file_uri(uri), path.map(PathBuf::from), "{uri}");
        }
    }
}
