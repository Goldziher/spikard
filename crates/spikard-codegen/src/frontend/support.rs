//! What a back end can generate, and reports about the operations it cannot.

use super::diagnostic::{DiagnosticKind, Diagnostics};
use crate::ir::{Api, HttpMethod, MediaKind, MediaType, Operation, OperationBinding};

/// The HTTP constructs a back end generates code for.
///
/// The representation carries every method and media type, so the front end does not report them. A
/// back end that skips some declares what it handles here, and [`Parsed::supported_by`] reports the
/// rest.
///
/// [`Parsed::supported_by`]: super::Parsed::supported_by
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Support {
    pub methods: &'static [HttpMethod],
    pub request_bodies: &'static [MediaKind],
    pub response_bodies: &'static [MediaKind],
}

impl Support {
    /// Report what `api` contains beyond this support. A skipped operation is reported once, without
    /// its bodies.
    pub(super) fn check(&self, api: &Api, diagnostics: &mut Diagnostics) {
        for operation in &api.operations {
            let skipped = match &operation.binding {
                OperationBinding::Http { method, .. } if self.methods.contains(method) => None,
                OperationBinding::Http { method, .. } => {
                    Some(format!("no code is generated for `{method}` operations"))
                }
                OperationBinding::JsonRpc { .. } => Some("no code is generated for JSON-RPC methods".to_owned()),
            };
            if let Some(message) = skipped {
                diagnostics.push(DiagnosticKind::Unsupported, operation.pointer.clone(), message);
                continue;
            }
            self.check_bodies(operation, diagnostics);
        }
    }

    fn check_bodies(&self, operation: &Operation, diagnostics: &mut Diagnostics) {
        let request = operation.request_body.iter().flat_map(|body| &body.content);
        let responses = operation.responses.iter().flat_map(|response| &response.content);
        report(request, self.request_bodies, "request", diagnostics);
        report(responses, self.response_bodies, "response", diagnostics);
    }
}

fn report<'a>(
    content: impl Iterator<Item = &'a MediaType>,
    supported: &[MediaKind],
    what: &str,
    diagnostics: &mut Diagnostics,
) {
    for media_type in content.filter(|media_type| !supported.contains(&media_type.kind())) {
        diagnostics.push(
            DiagnosticKind::Unsupported,
            media_type.pointer.clone(),
            format!("no typed {what} body is generated for `{}`", media_type.content_type),
        );
    }
}
