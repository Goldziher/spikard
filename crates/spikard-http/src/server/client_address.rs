//! The address of the client behind a request, for the rate limiter.
//!
//! The address is the peer of the connection. A forwarding header is text that any client can send,
//! so `X-Forwarded-For` counts only when the peer is a configured proxy, and it is read from the
//! right: each proxy appends the address it saw, so entries further left are less trustworthy.

use crate::ConfigError;
use axum::extract::ConnectInfo;
use axum::http::{Extensions, HeaderMap};
use std::net::{IpAddr, SocketAddr};

const X_FORWARDED_FOR: &str = "x-forwarded-for";
const IPV4_BITS: u8 = 32;
const IPV6_BITS: u8 = 128;
/// Length of the `::ffff:0:0` prefix of an IPv4-mapped IPv6 address.
const IPV4_MAPPED_PREFIX: u8 = IPV6_BITS - IPV4_BITS;

/// The reverse proxies whose `X-Forwarded-For` header is believed. Empty by default.
#[derive(Debug, Clone, Default)]
pub(crate) struct TrustedProxies {
    networks: Vec<IpNetwork>,
}

impl TrustedProxies {
    /// Parse a list of IP addresses and CIDR blocks. `field` is the path of the setting.
    pub(crate) fn from_config(field: &str, proxies: &[String]) -> Result<Self, ConfigError> {
        let networks = proxies
            .iter()
            .enumerate()
            .map(|(index, proxy)| {
                IpNetwork::parse(proxy).ok_or_else(|| ConfigError::InvalidValue {
                    field: format!("{field}[{index}]"),
                    reason: format!("`{proxy}` is not an IP address or a CIDR block such as 10.0.0.0/8"),
                })
            })
            .collect::<Result<_, _>>()?;
        Ok(Self { networks })
    }

    /// The client address of a request, or `None` when the connection has no peer address.
    pub(crate) fn client_address(&self, headers: &HeaderMap, extensions: &Extensions) -> Option<IpAddr> {
        let ConnectInfo(peer) = extensions.get::<ConnectInfo<SocketAddr>>()?;
        Some(self.resolve(peer.ip().to_canonical(), headers))
    }

    /// Walk back from `peer` through the proxies. The result is the first address that is not a
    /// proxy; an entry that is not an address ends the walk at the last good one.
    fn resolve(&self, peer: IpAddr, headers: &HeaderMap) -> IpAddr {
        let mut address = peer;
        if !self.contains(address) {
            return address;
        }
        for value in headers.get_all(X_FORWARDED_FOR).iter().rev() {
            let Ok(value) = value.to_str() else {
                return address;
            };
            for entry in value.rsplit(',') {
                let Some(forwarded) = parse_forwarded(entry) else {
                    return address;
                };
                address = forwarded;
                if !self.contains(address) {
                    return address;
                }
            }
        }
        address
    }

    fn contains(&self, address: IpAddr) -> bool {
        self.networks.iter().any(|network| network.contains(address))
    }
}

/// Parse one entry of the header: an address, optionally with a port or in brackets.
fn parse_forwarded(entry: &str) -> Option<IpAddr> {
    let entry = entry.trim();
    let bracketed = || entry.strip_prefix('[')?.strip_suffix(']')?.parse::<IpAddr>().ok();
    entry
        .parse::<IpAddr>()
        .ok()
        .or_else(|| entry.parse::<SocketAddr>().ok().map(|address| address.ip()))
        .or_else(bracketed)
        .map(|address| address.to_canonical())
}

/// A CIDR block. Host bits in the configured address are ignored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IpNetwork {
    V4 { network: u32, mask: u32 },
    V6 { network: u128, mask: u128 },
}

impl IpNetwork {
    fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(parse_prefix(prefix)?)),
            None => (text, None),
        };
        match address.parse::<IpAddr>().ok()? {
            IpAddr::V4(address) => Self::v4(address.to_bits(), prefix.unwrap_or(IPV4_BITS)),
            IpAddr::V6(address) => {
                let prefix = prefix.unwrap_or(IPV6_BITS);
                match address.to_ipv4_mapped() {
                    Some(mapped) if prefix >= IPV4_MAPPED_PREFIX => {
                        Self::v4(mapped.to_bits(), prefix - IPV4_MAPPED_PREFIX)
                    }
                    _ => Self::v6(address.to_bits(), prefix),
                }
            }
        }
    }

    fn v4(address: u32, prefix: u8) -> Option<Self> {
        let host_bits = IPV4_BITS.checked_sub(prefix)?;
        let mask = u32::MAX.checked_shl(u32::from(host_bits)).unwrap_or(0);
        Some(Self::V4 {
            network: address & mask,
            mask,
        })
    }

    fn v6(address: u128, prefix: u8) -> Option<Self> {
        let host_bits = IPV6_BITS.checked_sub(prefix)?;
        let mask = u128::MAX.checked_shl(u32::from(host_bits)).unwrap_or(0);
        Some(Self::V6 {
            network: address & mask,
            mask,
        })
    }

    fn contains(self, address: IpAddr) -> bool {
        match (self, address) {
            (Self::V4 { network, mask }, IpAddr::V4(address)) => address.to_bits() & mask == network,
            (Self::V6 { network, mask }, IpAddr::V6(address)) => address.to_bits() & mask == network,
            _ => false,
        }
    }
}

/// `u8::from_str` alone also accepts a leading `+`.
fn parse_prefix(text: &str) -> Option<u8> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse().ok())
        .flatten()
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::HeaderValue;

    fn proxies(list: &[&str]) -> TrustedProxies {
        let list: Vec<String> = list.iter().map(ToString::to_string).collect();
        TrustedProxies::from_config("trusted_proxies", &list).expect("valid proxies")
    }

    fn resolve(trusted: &[&str], peer: &str, forwarded: &[&str]) -> String {
        let mut headers = HeaderMap::new();
        for value in forwarded {
            headers.append(X_FORWARDED_FOR, HeaderValue::from_str(value).expect("header value"));
        }
        let mut extensions = Extensions::new();
        extensions.insert(ConnectInfo(peer.parse::<SocketAddr>().expect("socket address")));
        proxies(trusted)
            .client_address(&headers, &extensions)
            .expect("the request has a peer")
            .to_string()
    }

    #[test]
    fn the_header_is_ignored_unless_the_peer_is_trusted() {
        assert_eq!(resolve(&[], "10.0.0.1:4000", &["203.0.113.7"]), "10.0.0.1");
        assert_eq!(
            resolve(&["10.0.0.0/8"], "192.0.2.1:4000", &["203.0.113.7"]),
            "192.0.2.1"
        );
        assert_eq!(
            resolve(&["10.0.0.0/8"], "10.0.0.1:4000", &["203.0.113.7"]),
            "203.0.113.7"
        );
        assert_eq!(resolve(&["10.0.0.0/8"], "10.0.0.1:4000", &[]), "10.0.0.1");
    }

    #[test]
    fn the_walk_starts_at_the_right_and_stops_at_the_first_untrusted_address() {
        let trusted = ["10.0.0.0/8"];
        assert_eq!(
            resolve(&trusted, "10.0.0.1:1", &["198.51.100.1, 203.0.113.7, 10.0.0.2"]),
            "203.0.113.7"
        );
        assert_eq!(
            resolve(&trusted, "10.0.0.1:1", &["198.51.100.1", "203.0.113.7", "10.0.0.2"]),
            "203.0.113.7",
            "several header lines read as one list"
        );
        assert_eq!(resolve(&trusted, "10.0.0.1:1", &["10.0.0.3, 10.0.0.2"]), "10.0.0.3");
    }

    #[test]
    fn a_malformed_entry_ends_the_walk_at_the_last_good_address() {
        let trusted = ["10.0.0.0/8"];
        for malformed in ["unknown", "", "203.0.113.7.8", "203.0.113.7, "] {
            assert_eq!(
                resolve(&trusted, "10.0.0.1:1", &[malformed]),
                "10.0.0.1",
                "{malformed:?}"
            );
        }
        assert_eq!(
            resolve(&trusted, "10.0.0.1:1", &["203.0.113.7, unknown, 10.0.0.2"]),
            "10.0.0.2"
        );
    }

    #[test]
    fn entries_may_carry_a_port_or_brackets() {
        let trusted = ["10.0.0.0/8"];
        for (entry, address) in [
            ("203.0.113.7:51000", "203.0.113.7"),
            ("2001:db8::7", "2001:db8::7"),
            ("[2001:db8::7]", "2001:db8::7"),
            ("[2001:db8::7]:51000", "2001:db8::7"),
            ("::ffff:203.0.113.7", "203.0.113.7"),
        ] {
            assert_eq!(resolve(&trusted, "10.0.0.1:1", &[entry]), address, "{entry}");
        }
    }

    #[test]
    fn an_ipv4_peer_on_a_dual_stack_socket_is_an_ipv4_address() {
        assert_eq!(
            resolve(&["10.0.0.0/8"], "[::ffff:10.0.0.1]:1", &["203.0.113.7"]),
            "203.0.113.7"
        );
        assert_eq!(
            resolve(&["::ffff:10.0.0.0/104"], "10.0.0.1:1", &["203.0.113.7"]),
            "203.0.113.7"
        );
    }

    #[test]
    fn a_request_without_a_connection_has_no_address() {
        let address = proxies(&["10.0.0.0/8"]).client_address(&HeaderMap::new(), &Extensions::new());
        assert_eq!(address, None);
    }

    #[test]
    fn blocks_match_on_their_prefix() {
        for (block, inside, outside) in [
            ("10.1.2.3", "10.1.2.3", "10.1.2.4"),
            ("10.1.2.3/8", "10.200.0.1", "11.0.0.1"),
            ("192.0.2.128/25", "192.0.2.200", "192.0.2.100"),
            ("0.0.0.0/0", "255.255.255.255", "::1"),
            ("2001:db8::/32", "2001:db8:ffff::1", "2001:db9::1"),
            ("::/0", "2001:db8::1", "10.0.0.1"),
        ] {
            let proxies = proxies(&[block]);
            assert!(
                proxies.contains(inside.parse().expect("address")),
                "{block} holds {inside}"
            );
            assert!(
                !proxies.contains(outside.parse().expect("address")),
                "{block} lacks {outside}"
            );
        }
    }

    #[test]
    fn an_invalid_entry_names_its_position() {
        for invalid in [
            "",
            "proxy.internal",
            "10.0.0.0/33",
            "::/129",
            "10.0.0.0/",
            "10.0.0.0/+8",
            "10.0.0/8",
        ] {
            let list = ["10.0.0.1".to_string(), invalid.to_string()];
            let error = TrustedProxies::from_config("trusted_proxies", &list).expect_err(invalid);
            assert!(error.to_string().starts_with("trusted_proxies[1]: "), "{error}");
        }
    }
}
