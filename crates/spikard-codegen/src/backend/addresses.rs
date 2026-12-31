//! Which channels get code when their addresses fit the same requests.
//!
//! The runtime opens a request with one handler, so channels with the same address are treated alike: when
//! one of them cannot have code or their security requirements differ, none of them gets it. Whether an
//! address gets code does not depend on the order in the document. When it does, the first channel with the
//! address has the code.
//!
//! Channels whose addresses differ but fit some of the same requests all get code, with one exception. When a
//! language has no code for a channel because its handlers do not see the request, an open channel with an
//! overlapping address gets none either: its handler would answer requests for the other channel.

use std::collections::{BTreeMap, BTreeSet};
use std::ptr;
use std::str::Split;

use super::streams::Streams;
use crate::ir::{SecurityRequirement, Stream, StreamAction, StreamTransport};

/// What is decided for a channel.
pub(super) struct Plan {
    pub(super) has_code: bool,
    /// What to report about the decision and about the addresses that overlap.
    pub(super) notes: Vec<String>,
}

/// Why a language has no code for a channel.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Cause {
    NoMessage,
    NoEvent,
    OnlySends,
    Security,
}

impl Cause {
    /// The reason for the channel itself.
    const fn own(self) -> &'static str {
        match self {
            Self::NoMessage => "it has no message that the application sends or receives",
            Self::NoEvent => "the application sends no event on it",
            Self::OnlySends => "the Rust generator does not support a channel on which the application only sends",
            Self::Security => "the Rust generator does not support a channel with security requirements",
        }
    }

    /// The reason for the other channels with the same address.
    const fn shared(self) -> &'static str {
        match self {
            Self::NoMessage => {
                "another channel with the same address has no message that the application sends or receives"
            }
            Self::NoEvent => "the application sends no event on another channel with the same address",
            Self::OnlySends => {
                "the Rust generator does not support another channel with the same address, on which the application \
                 only sends"
            }
            Self::Security => {
                "the Rust generator does not support the security requirements of another channel with the same address"
            }
        }
    }
}

const DIFFERENT_SECURITY: &str = "another channel with the same address has other security requirements";
const OVERLAPPING_SECURITY: &str =
    "the Rust generator does not support the security requirements of a channel with an overlapping address";
const SHARED_OVERLAPPING_SECURITY: &str = "another channel with the same address overlaps a channel whose security \
     requirements the Rust generator does not support";

/// The scopes of the schemes that a client needs together.
type Alternative<'a> = BTreeMap<&'a str, BTreeSet<&'a str>>;

/// The lists of alternatives that a client has to satisfy together. Empty when an anonymous client is
/// allowed.
type Requirement<'a> = BTreeSet<BTreeSet<Alternative<'a>>>;

/// What a client needs to use a channel, by direction. The operations of one direction are not told apart.
#[derive(PartialEq, Eq)]
struct Access<'a> {
    receive: BTreeSet<Requirement<'a>>,
    send: BTreeSet<Requirement<'a>>,
}

impl<'a> Access<'a> {
    fn of(stream: &'a Stream) -> Self {
        let direction = |action: StreamAction| -> BTreeSet<_> {
            stream
                .operations
                .iter()
                .filter(|operation| operation.action == action)
                .map(|operation| requirement([&stream.security, &operation.security]))
                .collect()
        };
        let mut receive = direction(StreamAction::Receive);
        let mut send = direction(StreamAction::Send);
        if receive.is_empty() && send.is_empty() {
            receive.insert(requirement([&stream.security]));
        }
        // A direction without operations gives a client nothing, so it must not count as a difference.
        if receive.is_empty() {
            receive.clone_from(&send);
        } else if send.is_empty() {
            send.clone_from(&receive);
        }
        Self { receive, send }
    }

    /// Whether an anonymous client cannot use the whole channel.
    fn is_secured(&self) -> bool {
        self.receive
            .iter()
            .chain(&self.send)
            .any(|requirement| !requirement.is_empty())
    }
}

struct Channel<'a> {
    stream: &'a Stream,
    route: String,
    causes: Vec<Cause>,
    access: Access<'a>,
}

impl Channel<'_> {
    /// Whether the channel has security requirements that a handler cannot check.
    fn is_uncheckable(&self) -> bool {
        self.causes.contains(&Cause::Security)
    }

    /// Whether the handler of this channel would get requests for `other`, whose requirements nothing checks.
    fn exposes(&self, other: &Self) -> bool {
        !self.is_uncheckable()
            && other.is_uncheckable()
            && self.route != other.route
            && overlaps(&self.stream.address, &other.stream.address)
    }
}

/// The decision for a channel, before the overlaps are known.
enum Fate {
    Served,
    /// The channel before it with the same address has the code.
    Duplicate,
    Refused(Vec<&'static str>),
}

/// A plan for each of `streams`, in their order.
pub(super) fn plans(streams: &[Stream], language: &Streams) -> Vec<Plan> {
    let channels: Vec<_> = streams
        .iter()
        .map(|stream| {
            let access = Access::of(stream);
            Channel {
                stream,
                route: route(&stream.address),
                causes: causes(stream, access.is_secured(), language),
                access,
            }
        })
        .collect();
    let fates: Vec<_> = (0..)
        .zip(&channels)
        .map(|(index, channel)| fate(channel, index, &channels, language))
        .collect();
    channels
        .iter()
        .zip(&fates)
        .map(|(channel, fate)| {
            let mut notes: Vec<_> = match fate {
                Fate::Served => None,
                Fate::Duplicate => Some("another channel has the same address".to_owned()),
                Fate::Refused(reasons) => Some(reasons.join("; ")),
            }
            .map(|reasons| format!("no code is generated for this channel: {reasons}"))
            .into_iter()
            .collect();
            notes.extend(
                channels
                    .iter()
                    .zip(&fates)
                    .filter_map(|(other, other_fate)| overlap(channel, fate, other, other_fate)),
            );
            Plan {
                has_code: matches!(fate, Fate::Served),
                notes,
            }
        })
        .collect()
}

/// Whether an anonymous client cannot use the whole channel.
pub(super) fn is_secured(stream: &Stream) -> bool {
    Access::of(stream).is_secured()
}

/// All of `lists`, without those that an anonymous client satisfies.
fn requirement<const N: usize>(lists: [&Vec<SecurityRequirement>; N]) -> Requirement<'_> {
    lists
        .into_iter()
        .filter(|alternatives| {
            !alternatives.is_empty() && alternatives.iter().all(|alternative| !alternative.schemes.is_empty())
        })
        .map(|alternatives| alternatives.iter().map(alternative).collect())
        .collect()
}

fn alternative(requirement: &SecurityRequirement) -> Alternative<'_> {
    requirement
        .schemes
        .iter()
        .map(|used| (used.scheme.as_str(), used.scopes.iter().map(String::as_str).collect()))
        .collect()
}

/// Why `language` has no code for the channel, whatever the other channels are. An unchecked requirement
/// would open a channel that the document protects.
fn causes(stream: &Stream, is_secured: bool, language: &Streams) -> Vec<Cause> {
    let is_socket = stream.transport == StreamTransport::WebSocket;
    let has_received = !stream.messages_for(StreamAction::Receive).is_empty();
    let has_sent = !stream.messages_for(StreamAction::Send).is_empty();
    let messages = if !has_received && !has_sent {
        Some(Cause::NoMessage)
    } else if !is_socket && !has_sent {
        Some(Cause::NoEvent)
    } else if is_socket && !has_received && !language.has_push {
        Some(Cause::OnlySends)
    } else {
        None
    };
    let security = (is_secured && !language.has_request).then_some(Cause::Security);
    messages.into_iter().chain(security).collect()
}

/// The decision for `channel`, which is at `index` in `channels`.
fn fate(channel: &Channel<'_>, index: usize, channels: &[Channel<'_>], language: &Streams) -> Fate {
    let others = || {
        channels
            .iter()
            .filter(|other| !ptr::eq(*other, channel) && other.route == channel.route)
    };
    let shared: BTreeSet<_> = others().flat_map(|other| other.causes.iter().copied()).collect();
    let mut reasons: Vec<_> = channel.causes.iter().map(|cause| cause.own()).collect();
    reasons.extend(shared.into_iter().map(Cause::shared));
    // Without the request, a requirement is a cause already.
    if language.has_request && others().any(|other| other.access != channel.access) {
        reasons.push(DIFFERENT_SECURITY);
    }
    // All channels with the address count: `{*rest}` and `{id}` are one route but overlap other addresses.
    let is_exposing = |member: &Channel<'_>| channels.iter().any(|other| member.exposes(other));
    if is_exposing(channel) {
        reasons.push(OVERLAPPING_SECURITY);
    } else if !channel.is_uncheckable() && others().any(is_exposing) {
        reasons.push(SHARED_OVERLAPPING_SECURITY);
    }
    if !reasons.is_empty() {
        Fate::Refused(reasons)
    } else if channels.iter().take(index).any(|other| other.route == channel.route) {
        Fate::Duplicate
    } else {
        Fate::Served
    }
}

/// What to report about `channel` when a request can fit its address and the one of `other`, and the two
/// have different security requirements.
fn overlap(channel: &Channel<'_>, fate: &Fate, other: &Channel<'_>, other_fate: &Fate) -> Option<String> {
    let effect = match (fate, other_fate) {
        (Fate::Served, Fate::Served) => "; a request that fits both gets the handler of only one of them",
        (Fate::Served, Fate::Refused(_)) => " and no code; the handler of this channel gets the requests that fit both",
        (Fate::Refused(_), Fate::Served) => "; the handler of that channel gets the requests that fit both",
        (Fate::Refused(_), Fate::Refused(_)) if channel.exposes(other) || other.exposes(channel) => {
            "; no code is generated for either"
        }
        // Neither has a handler, or a channel with the same address stands for it.
        (Fate::Refused(_), Fate::Refused(_)) | (Fate::Duplicate, _) | (_, Fate::Duplicate) => return None,
    };
    let is_reported = channel.route != other.route
        && channel.access != other.access
        && overlaps(&channel.stream.address, &other.stream.address);
    is_reported.then(|| {
        format!(
            "the address overlaps `{}` of the channel `{}`, which has other security requirements{effect}",
            other.stream.address, other.stream.id
        )
    })
}

/// The address without the names of its parameters: `/a/{x}` and `/a/{y}` are one route.
fn route(address: &str) -> String {
    let mut route = String::with_capacity(address.len());
    let mut in_name = false;
    for character in address.chars() {
        in_name &= character != '}';
        if !in_name {
            route.push(character);
        }
        in_name |= character == '{';
    }
    route
}

/// Whether one path can fit both addresses. Where a segment has several parameters the answer can be
/// `true` without such a path.
fn overlaps(left: &str, right: &str) -> bool {
    let mut left = left.split('/');
    let mut right = right.split('/');
    loop {
        match (left.next(), right.next()) {
            (None, None) => return true,
            (Some(first), Some(second)) => {
                // `{*rest}` takes all segments that are left.
                let has_text =
                    |segment: &str, rest: &Split<'_, char>| !segment.is_empty() || rest.clone().next().is_some();
                if (first.starts_with("{*") && has_text(second, &right))
                    || (second.starts_with("{*") && has_text(first, &left))
                {
                    return true;
                }
                if !segments_overlap(first, second) {
                    return false;
                }
            }
            _ => return false,
        }
    }
}

fn segments_overlap(left: &str, right: &str) -> bool {
    // A parameter has at least one character.
    let fits = |text: &str, (start, end): (&str, &str)| {
        text.len() > start.len() + end.len() && text.starts_with(start) && text.ends_with(end)
    };
    match (fixed_ends(left), fixed_ends(right)) {
        (None, None) => left == right,
        (Some(ends), None) => fits(right, ends),
        (None, Some(ends)) => fits(left, ends),
        (Some((start, end)), Some((other_start, other_end))) => {
            (start.starts_with(other_start) || other_start.starts_with(start))
                && (end.ends_with(other_end) || other_end.ends_with(end))
        }
    }
}

/// The text before the first and after the last parameter of a segment. `None` without a parameter.
fn fixed_ends(segment: &str) -> Option<(&str, &str)> {
    let (start, rest) = segment.split_once('{')?;
    let (_, end) = rest.rsplit_once('}')?;
    Some((start, end))
}

#[cfg(test)]
mod tests {
    use super::{overlaps, route};

    #[test]
    fn the_name_of_a_parameter_is_not_part_of_the_route() {
        assert_eq!(route("/rooms/{id}/log"), route("/rooms/{name}/log"));
        assert_ne!(route("/rooms/{id}"), route("/rooms/id"));
    }

    #[test]
    fn addresses_overlap_when_a_path_fits_both() {
        for (left, right, expected) in [
            ("/rooms/{id}", "/rooms/public", true),
            ("/rooms/{id}", "/rooms/{name}", true),
            ("/{kind}/public", "/rooms/{id}", true),
            ("/rooms/{id}", "/users/{id}", false),
            ("/rooms/{id}", "/rooms/public/log", false),
            ("/rooms/{id}", "/rooms", false),
            ("/rooms/{id}", "/rooms/", false),
            ("/rooms/a", "/rooms/b", false),
            ("/rooms/v{id}", "/rooms/v1", true),
            ("/rooms/v{id}", "/rooms/v", false),
            ("/rooms/v{id}", "/rooms/w{id}", false),
            ("/rooms/{id}.json", "/rooms/{id}.xml", false),
            ("/rooms/{*rest}", "/rooms/public/log", true),
            ("/rooms/{*rest}", "/users/public", false),
            ("/rooms/{*rest}", "/rooms//log", true),
            ("/rooms/{*rest}", "/rooms/", false),
        ] {
            assert_eq!(overlaps(left, right), expected, "{left} {right}");
            assert_eq!(overlaps(right, left), expected, "{right} {left}");
        }
    }
}
