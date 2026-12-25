//! The place of a request in a distributed trace, in the terms of W3C Trace Context.

use std::sync::Arc;
use uuid::Uuid;

/// The bit of the trace flags that says that the caller records the trace
const SAMPLED: u8 = 0x01;

/// The trace that a request belongs to, and the position of the request in it
///
/// A handler that calls another service sends [`to_traceparent`](Self::to_traceparent) and
/// [`tracestate`](Self::tracestate) along, so that the call joins the same trace.
///
/// # Example
///
/// ```
/// use spikard_core::TraceContext;
///
/// let request = TraceContext::new_root();
/// let call = request.child();
///
/// assert_eq!(call.trace_id(), request.trace_id());
/// assert_eq!(call.parent_span_id(), Some(request.span_id()));
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
#[cfg_attr(alef, alef(skip))]
pub struct TraceContext {
    trace_id: [u8; 16],
    span_id: [u8; 8],
    parent_span_id: Option<[u8; 8]>,
    flags: u8,
    tracestate: Option<Arc<str>>,
}

impl TraceContext {
    /// Start a new trace. It counts as not sampled, because nothing recorded it.
    #[must_use]
    pub fn new_root() -> Self {
        Self {
            trace_id: Uuid::new_v4().into_bytes(),
            span_id: new_span_id(),
            parent_span_id: None,
            flags: 0,
            tracestate: None,
        }
    }

    /// The context of an operation inside this one: the same trace, a new span ID, and this span as the parent.
    #[must_use]
    pub fn child(&self) -> Self {
        Self {
            span_id: new_span_id(),
            parent_span_id: Some(self.span_id),
            ..self.clone()
        }
    }

    /// The ID of the trace: 32 lowercase hexadecimal digits
    #[must_use]
    pub fn trace_id(&self) -> String {
        format!("{:032x}", u128::from_be_bytes(self.trace_id))
    }

    /// The ID of this span: 16 lowercase hexadecimal digits
    #[must_use]
    pub fn span_id(&self) -> String {
        span_id_text(self.span_id)
    }

    /// The ID of the span that caused this one. `None` at the start of a trace.
    #[must_use]
    pub fn parent_span_id(&self) -> Option<String> {
        self.parent_span_id.map(span_id_text)
    }

    /// Whether the caller records the trace
    #[must_use]
    pub const fn is_sampled(&self) -> bool {
        self.flags & SAMPLED != 0
    }

    /// The value of the `tracestate` header
    #[must_use]
    pub fn tracestate(&self) -> Option<&str> {
        self.tracestate.as_deref()
    }

    /// The value of a `traceparent` header that names this span as the parent
    #[must_use]
    pub fn to_traceparent(&self) -> String {
        format!("00-{}-{}-{:02x}", self.trace_id(), self.span_id(), self.flags)
    }
}

/// A version 4 UUID sets a bit of its first half, so the ID is never the invalid one with zeros only.
fn new_span_id() -> [u8; 8] {
    Uuid::new_v4().as_u64_pair().0.to_be_bytes()
}

fn span_id_text(id: [u8; 8]) -> String {
    format!("{:016x}", u64::from_be_bytes(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_have_their_full_length_with_leading_zeros() {
        let mut trace_id = [0; 16];
        trace_id[15] = 0xab;
        let context = TraceContext {
            trace_id,
            span_id: [0, 0, 0, 0, 0, 0, 0, 0x0c],
            parent_span_id: None,
            flags: SAMPLED,
            tracestate: None,
        };

        assert_eq!(context.trace_id(), "000000000000000000000000000000ab");
        assert_eq!(context.span_id(), "000000000000000c");
        assert!(context.is_sampled());
        assert_eq!(
            context.to_traceparent(),
            "00-000000000000000000000000000000ab-000000000000000c-01"
        );
    }

    #[test]
    fn a_child_stays_in_the_trace_with_a_span_of_its_own() {
        let root = TraceContext::new_root();

        let child = root.child();

        assert_eq!(root.parent_span_id(), None);
        assert!(!root.is_sampled());
        assert_eq!(child.trace_id(), root.trace_id());
        assert_ne!(child.span_id(), root.span_id());
        assert_eq!(child.parent_span_id(), Some(root.span_id()));
    }

    #[test]
    fn every_root_starts_a_trace_of_its_own() {
        assert_ne!(TraceContext::new_root().trace_id(), TraceContext::new_root().trace_id());
    }
}
