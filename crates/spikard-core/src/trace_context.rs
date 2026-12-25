//! The place of a request in a distributed trace, in the terms of W3C Trace Context.

use serde::{Deserialize, Serialize};
use std::sync::Arc;
use uuid::Uuid;

/// The bit of the trace flags that says that the caller records the trace
const SAMPLED: u8 = 0x01;
/// The version that the specification forbids
const INVALID_VERSION: u128 = 0xff;
/// The most entries that a `tracestate` may have
const MAX_TRACESTATE_ENTRIES: usize = 32;
/// The longest `tracestate` that is passed on, in bytes
const MAX_TRACESTATE_LEN: usize = 512;
/// Entries over this length are the first to go when a `tracestate` is too long
const LONG_TRACESTATE_ENTRY_LEN: usize = 128;

/// The trace that a request belongs to, and the position of the request in it
///
/// A handler that calls another service sends [`to_traceparent`](Self::to_traceparent) and
/// [`tracestate`](Self::tracestate) along, so that the call joins the same trace.
///
/// `Serialize` writes an object with the keys `trace_id`, `span_id`, `parent_span_id`, `sampled`, `tracestate` and
/// `traceparent`.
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(into = "WireTraceContext", try_from = "WireTraceContext")]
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
    /// The context that the headers of a caller describe, by the rules of W3C Trace Context level 1.
    ///
    /// The result is the span of the caller. The work that the call causes is a [`child`](Self::child) of it.
    ///
    /// `None` if `traceparent` is malformed, has an ID with zeros only or has the version `ff`. A `tracestate` that is
    /// malformed is left out. One that is longer than 512 bytes loses entries: first those over 128 bytes, then those at
    /// the end.
    ///
    /// # Example
    ///
    /// ```
    /// use spikard_core::TraceContext;
    ///
    /// let header = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";
    /// let caller = TraceContext::parse(header, Some("vendor=1")).expect("a valid header");
    ///
    /// assert_eq!(caller.trace_id(), "0af7651916cd43dd8448eb211c80319c");
    /// assert_eq!(caller.child().parent_span_id().as_deref(), Some("b7ad6b7169203331"));
    /// ```
    #[must_use]
    pub fn parse(traceparent: &str, tracestate: Option<&str>) -> Option<Self> {
        let mut fields = traceparent.split('-');
        let version = parse_hex(fields.next()?, 2)?;
        let trace_id = parse_hex(fields.next()?, 32).filter(|id| *id != 0)?;
        let span_id = parse_span_id(fields.next()?)?;
        let flags = u8::try_from(parse_hex(fields.next()?, 2)?).ok()?;
        // Only a later version can have more fields.
        if version == INVALID_VERSION || (version == 0 && fields.next().is_some()) {
            return None;
        }
        Some(Self {
            trace_id: trace_id.to_be_bytes(),
            span_id,
            parent_span_id: None,
            // The other bits have no meaning in level 1, which wants them cleared.
            flags: flags & SAMPLED,
            tracestate: tracestate.and_then(parse_tracestate),
        })
    }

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

/// The value of `text` if it is exactly `digits` lowercase hexadecimal digits.
fn parse_hex(text: &str, digits: usize) -> Option<u128> {
    let is_hex = |byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f');
    if text.len() != digits || !text.bytes().all(is_hex) {
        return None;
    }
    u128::from_str_radix(text, 16).ok()
}

fn parse_span_id(text: &str) -> Option<[u8; 8]> {
    let id = u64::try_from(parse_hex(text, 16)?).ok()?;
    (id != 0).then(|| id.to_be_bytes())
}

/// The entries of a `tracestate` without empty ones and surrounding blanks. `None` if one is malformed.
fn parse_tracestate(value: &str) -> Option<Arc<str>> {
    let mut keys = Vec::new();
    let mut entries = Vec::new();
    for entry in value.split(',').map(|entry| entry.trim_matches([' ', '\t'])) {
        if entry.is_empty() {
            continue;
        }
        let (key, value) = entry.split_once('=')?;
        let is_valid = is_tracestate_key(key) && is_tracestate_value(value);
        if !is_valid || keys.len() == MAX_TRACESTATE_ENTRIES || keys.contains(&key) {
            return None;
        }
        keys.push(key);
        entries.push(entry);
    }

    if joined_len(&entries) > MAX_TRACESTATE_LEN {
        entries.retain(|entry| entry.len() <= LONG_TRACESTATE_ENTRY_LEN);
    }
    while joined_len(&entries) > MAX_TRACESTATE_LEN {
        entries.pop();
    }
    (!entries.is_empty()).then(|| Arc::from(entries.join(",")))
}

/// The length of the entries with a comma between them.
fn joined_len(entries: &[&str]) -> usize {
    let with_commas: usize = entries.iter().map(|entry| entry.len() + 1).sum();
    with_commas.saturating_sub(1)
}

/// Whether `key` is a name, or a tenant and a system with an `@` between them.
fn is_tracestate_key(key: &str) -> bool {
    let is_name = |name: &str, max_len: usize| {
        let is_valid = |byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'_' | b'-' | b'*' | b'/');
        name.len() <= max_len && name.bytes().all(is_valid)
    };
    let starts_with_letter = |name: &str| name.starts_with(|first: char| first.is_ascii_lowercase());
    key.split_once('@').map_or_else(
        || starts_with_letter(key) && is_name(key, 256),
        |(tenant, system)| {
            tenant.starts_with(|first: char| first.is_ascii_lowercase() || first.is_ascii_digit())
                && is_name(tenant, 241)
                && starts_with_letter(system)
                && is_name(system, 14)
        },
    )
}

/// Whether `value`, which has no comma and no blank at its end, is allowed.
fn is_tracestate_value(value: &str) -> bool {
    (1..=256).contains(&value.len()) && value.bytes().all(|byte| matches!(byte, b' '..=b'~') && byte != b'=')
}

/// The JSON form of a [`TraceContext`], which the bindings read
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct WireTraceContext {
    trace_id: String,
    span_id: String,
    parent_span_id: Option<String>,
    sampled: bool,
    tracestate: Option<String>,
    traceparent: String,
}

impl From<TraceContext> for WireTraceContext {
    fn from(context: TraceContext) -> Self {
        Self {
            trace_id: context.trace_id(),
            span_id: context.span_id(),
            parent_span_id: context.parent_span_id(),
            sampled: context.is_sampled(),
            tracestate: context.tracestate().map(str::to_string),
            traceparent: context.to_traceparent(),
        }
    }
}

impl TryFrom<WireTraceContext> for TraceContext {
    type Error = &'static str;

    fn try_from(wire: WireTraceContext) -> Result<Self, Self::Error> {
        let mut context =
            Self::parse(&wire.traceparent, wire.tracestate.as_deref()).ok_or("`traceparent` is malformed")?;
        if let Some(id) = &wire.parent_span_id {
            context.parent_span_id = Some(parse_span_id(id).ok_or("`parent_span_id` is malformed")?);
        }
        if context.trace_id() != wire.trace_id
            || context.span_id() != wire.span_id
            || context.is_sampled() != wire.sampled
        {
            return Err("`traceparent` differs from the other fields of the trace context");
        }
        Ok(context)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const TRACE_ID: &str = "0af7651916cd43dd8448eb211c80319c";
    const SPAN_ID: &str = "b7ad6b7169203331";
    const TRACEPARENT: &str = "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01";

    fn parsed_tracestate(tracestate: &str) -> Option<String> {
        let context = TraceContext::parse(TRACEPARENT, Some(tracestate)).expect("a valid traceparent");
        context.tracestate().map(str::to_string)
    }

    #[test]
    fn a_valid_traceparent_is_the_span_of_the_caller() {
        let caller = TraceContext::parse(TRACEPARENT, Some("vendor=1")).expect("a valid header");

        assert_eq!(caller.trace_id(), TRACE_ID);
        assert_eq!(caller.span_id(), SPAN_ID);
        assert_eq!(caller.parent_span_id(), None);
        assert!(caller.is_sampled());
        assert_eq!(caller.tracestate(), Some("vendor=1"));
        assert_eq!(caller.to_traceparent(), TRACEPARENT);
    }

    #[test]
    fn an_outbound_call_keeps_the_trace_and_changes_the_span() {
        let caller = TraceContext::parse(TRACEPARENT, Some("vendor=1")).expect("a valid header");

        let header = caller.child().to_traceparent();

        let call = TraceContext::parse(&header, None).expect("a valid header");
        assert_eq!(call.trace_id(), TRACE_ID);
        assert_ne!(call.span_id(), SPAN_ID);
        assert!(call.is_sampled());
        assert_eq!(caller.child().tracestate(), Some("vendor=1"));
    }

    #[test]
    fn only_the_sampled_flag_is_kept() {
        for (flags, sampled, sent) in [("00", false, "00"), ("02", false, "00"), ("ff", true, "01")] {
            let context = TraceContext::parse(&format!("00-{TRACE_ID}-{SPAN_ID}-{flags}"), None).expect(flags);

            assert_eq!(context.is_sampled(), sampled, "{flags}");
            assert_eq!(context.to_traceparent(), format!("00-{TRACE_ID}-{SPAN_ID}-{sent}"));
        }
    }

    #[test]
    fn a_malformed_traceparent_is_refused() {
        for traceparent in [
            "",
            "00",
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331",
            "00-0af7651916cd43dd8448eb211c80319-b7ad6b7169203331-01",
            "00-0af7651916cd43dd8448eb211c80319c0-b7ad6b7169203331-01",
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b716920333-01",
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-1",
            "00-0AF7651916CD43DD8448EB211C80319C-B7AD6B7169203331-01",
            "00-+af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01",
            "00-00000000000000000000000000000000-b7ad6b7169203331-01",
            "00-0af7651916cd43dd8448eb211c80319c-0000000000000000-01",
            "ff-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01",
            "0-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01",
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01-",
            "00-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01-more",
            "cc-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01.more",
        ] {
            assert_eq!(TraceContext::parse(traceparent, None), None, "{traceparent:?}");
        }
    }

    #[test]
    fn a_later_version_can_have_more_fields() {
        for traceparent in [
            "cc-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01",
            "cc-0af7651916cd43dd8448eb211c80319c-b7ad6b7169203331-01-more-fields",
        ] {
            let context = TraceContext::parse(traceparent, None).expect(traceparent);
            assert_eq!(context.to_traceparent(), TRACEPARENT);
        }
    }

    #[test]
    fn blanks_and_empty_entries_leave_the_tracestate() {
        for (sent, kept) in [
            ("a=1", Some("a=1")),
            ("a=1 , \tb=x y,, tenant@system=2,", Some("a=1,b=x y,tenant@system=2")),
            ("0tenant@system=1", Some("0tenant@system=1")),
            ("", None),
            (" , ", None),
        ] {
            assert_eq!(parsed_tracestate(sent).as_deref(), kept, "{sent:?}");
        }
    }

    #[test]
    fn a_malformed_tracestate_is_dropped_as_a_whole() {
        let long_key = format!("{}=1", "k".repeat(257));
        let long_value = format!("a={}", "v".repeat(257));
        let many: Vec<String> = (0..33).map(|index| format!("k{index}=1")).collect();
        for tracestate in [
            "a",
            "a=",
            "=1",
            "A=1",
            "0a=1",
            "a=1=2",
            "a=1,a=2",
            "a b=1",
            "tenant@=1",
            "@system=1",
            "tenant@0system=1",
            "tenant@system-name-is-long=1",
            "good=1,a=caf\u{e9}",
            &long_key,
            &long_value,
            &many.join(","),
        ] {
            assert_eq!(parsed_tracestate(tracestate), None, "{tracestate:?}");
        }
    }

    #[test]
    fn a_long_tracestate_loses_long_entries_first_and_then_the_last() {
        let long = format!("long={}", "v".repeat(200));
        let short: Vec<String> = (0..5).map(|index| format!("k{index}={}", "v".repeat(97))).collect();

        let fits = format!("{long},{}", short[..3].join(","));
        assert_eq!(fits.len(), 508);
        assert_eq!(parsed_tracestate(&fits), Some(fits));
        assert_eq!(
            parsed_tracestate(&format!("{long},{}", short[..4].join(","))),
            Some(short[..4].join(","))
        );

        let six = format!("{},last=1234567", short.join(","));
        assert_eq!(six.len(), 517);
        assert_eq!(parsed_tracestate(&six), Some(short.join(",")));
    }

    #[test]
    fn the_wire_form_round_trips() {
        let request = TraceContext::parse(TRACEPARENT, Some("vendor=1"))
            .expect("a valid header")
            .child();

        let wire = serde_json::to_value(&request).unwrap();

        assert_eq!(
            wire,
            json!({
                "trace_id": TRACE_ID,
                "span_id": request.span_id(),
                "parent_span_id": SPAN_ID,
                "sampled": true,
                "tracestate": "vendor=1",
                "traceparent": request.to_traceparent(),
            })
        );
        assert_eq!(serde_json::from_value::<TraceContext>(wire).unwrap(), request);
    }

    #[test]
    fn a_wire_form_that_contradicts_itself_is_refused() {
        let valid = serde_json::to_value(TraceContext::new_root()).unwrap();
        for (key, value) in [
            ("trace_id", json!(TRACE_ID)),
            ("span_id", json!(SPAN_ID)),
            ("sampled", json!(true)),
            ("parent_span_id", json!("0000000000000000")),
            ("traceparent", json!("00")),
            ("extra", json!(1)),
        ] {
            let mut wire = valid.clone();
            wire[key] = value;
            assert!(serde_json::from_value::<TraceContext>(wire).is_err(), "{key}");
        }
    }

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
