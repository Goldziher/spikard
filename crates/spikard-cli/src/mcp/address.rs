//! Addresses that the HTTP transport may listen on.

use std::fmt;
use std::net::{IpAddr, SocketAddr};
use thiserror::Error;

/// The host can be reached from other machines and the caller did not ask for that.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{host} is not a loopback address: other machines could reach the MCP server")]
pub struct NonLoopbackHost {
    host: IpAddr,
}

/// Address to listen on. One that other machines can reach needs [`ListenAddress::reachable`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ListenAddress(SocketAddr);

impl ListenAddress {
    /// An address that only this machine can reach.
    ///
    /// # Errors
    ///
    /// Returns an error if `host` is not a loopback address.
    pub const fn loopback(host: IpAddr, port: u16) -> Result<Self, NonLoopbackHost> {
        if is_loopback(host) {
            Ok(Self::reachable(host, port))
        } else {
            Err(NonLoopbackHost { host })
        }
    }

    /// Any address, also one that other machines can reach.
    #[must_use]
    pub const fn reachable(host: IpAddr, port: u16) -> Self {
        Self(SocketAddr::new(host, port))
    }

    /// The address as the standard library represents it.
    #[must_use]
    pub const fn socket(self) -> SocketAddr {
        self.0
    }
}

impl fmt::Display for ListenAddress {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

/// Whether only this machine can reach `host`, also if IPv6 notation wraps an IPv4 address.
pub(super) const fn is_loopback(host: IpAddr) -> bool {
    host.to_canonical().is_loopback()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_loopback_hosts_pass_without_a_decision() {
        for (host, loopback) in [
            ("127.0.0.1", true),
            ("127.8.8.8", true),
            ("::1", true),
            ("::ffff:127.0.0.1", true),
            ("0.0.0.0", false),
            ("::", false),
            ("::ffff:0.0.0.0", false),
            ("192.168.1.5", false),
        ] {
            let host: IpAddr = host.parse().expect("IP address");
            assert_eq!(ListenAddress::loopback(host, 3001).is_ok(), loopback, "{host}");
            assert_eq!(ListenAddress::reachable(host, 3001).socket().ip(), host);
        }
    }
}
