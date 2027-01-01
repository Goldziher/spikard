//! The trace context of a request, from its headers.

use axum::http::{HeaderMap, HeaderValue};
use spikard_core::TraceContext;

const TRACEPARENT: &str = "traceparent";
const TRACESTATE: &str = "tracestate";

/// The trace that a request belongs to. Step 2 calls it once for each request.
///
/// The request continues the trace of its caller. Without a valid `traceparent` it starts a new trace.
#[must_use]
pub fn extract(headers: &HeaderMap) -> TraceContext {
    caller(headers).map_or_else(TraceContext::new_root, |caller| caller.child())
}

/// The span of the caller. Two `traceparent` headers count as malformed, because they can name two traces.
fn caller(headers: &HeaderMap) -> Option<TraceContext> {
    let mut lines = headers.get_all(TRACEPARENT).iter();
    let traceparent = lines.next()?.to_str().ok()?;
    if lines.next().is_some() {
        return None;
    }
    TraceContext::parse(traceparent, tracestate(headers).as_deref())
}

/// The `tracestate` headers as one list, in their order. `None` if one is not ASCII.
fn tracestate(headers: &HeaderMap) -> Option<String> {
    let lines = headers.get_all(TRACESTATE).iter().map(HeaderValue::to_str);
    let lines: Vec<&str> = lines.collect::<Result<_, _>>().ok()?;
    (!lines.is_empty()).then(|| lines.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderName;

    type Headers<'a> = &'a [(&'static str, &'a [u8])];

    const VALID: &[u8] = b"00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    const SPAN_ID: &str = "b7ad6b7169203331";

    fn extracted(headers: Headers<'_>) -> TraceContext {
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            let value = HeaderValue::from_bytes(value).expect("a header value");
            map.append(HeaderName::from_static(name), value);
        }
        extract(&map)
    }

    #[test]
    fn the_request_is_a_span_of_its_own_in_the_trace_of_the_caller() {
        let context = extracted(&[(TRACEPARENT, VALID)]);

        assert_eq!(context.trace_id(), "0af7651916cd43dd8448eb211c80319c");
        assert_eq!(context.parent_span_id().as_deref(), Some(SPAN_ID));
        assert_ne!(context.span_id(), SPAN_ID);
        assert!(context.is_sampled());
        assert_eq!(context.tracestate(), None);
    }

    #[test]
    fn several_tracestate_headers_are_one_list() {
        let context = extracted(&[(TRACEPARENT, VALID), (TRACESTATE, b"a=1,b=2"), (TRACESTATE, b"c=3")]);

        assert_eq!(context.tracestate(), Some("a=1,b=2,c=3"));
    }

    #[test]
    fn an_invalid_tracestate_does_not_lose_the_trace() {
        for tracestate in [&b"not a list"[..], b"a=caf\xe9"] {
            let context = extracted(&[(TRACEPARENT, VALID), (TRACESTATE, b"b=2"), (TRACESTATE, tracestate)]);

            assert_eq!(context.parent_span_id().as_deref(), Some(SPAN_ID));
            assert_eq!(context.tracestate(), None);
        }
    }

    #[test]
    fn without_one_valid_traceparent_a_new_trace_starts() {
        let cases: [Headers<'_>; 4] = [
            &[],
            &[(TRACESTATE, b"a=1")],
            &[(TRACEPARENT, b"00-caf\xe9")],
            &[(TRACEPARENT, VALID), (TRACEPARENT, VALID)],
        ];
        for headers in cases {
            let context = extracted(headers);

            assert_eq!(context.parent_span_id(), None, "{headers:?}");
            assert_ne!(context.trace_id(), "0af7651916cd43dd8448eb211c80319c", "{headers:?}");
            assert_eq!(context.tracestate(), None, "{headers:?}");
        }
    }
}
