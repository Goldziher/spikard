//! Servers, their variables and the transport their protocol stands for.

use super::{Frontend, Trail};
use crate::error::Result;
use crate::frontend::document::At;
use crate::ir::{SecurityRequirement, Server, ServerVariable, StreamTransport};

/// A server and what its channels inherit from it.
pub(super) struct ServerEntry {
    pub(super) trail: Trail,
    pub(super) server: Server,
    /// The protocol as the document writes it.
    pub(super) protocol: String,
    pub(super) security: Vec<SecurityRequirement>,
}

impl<'a> Frontend<'a> {
    pub(super) fn servers(&mut self) -> Result<Vec<ServerEntry>> {
        self.root
            .entries_of("servers")?
            .into_iter()
            .map(|(name, entry)| self.server(name, &entry))
            .collect()
    }

    fn server(&mut self, name: &str, entry: &At<'a>) -> Result<ServerEntry> {
        let resolved = self.resolve_required(entry, "a server")?;
        let at = &resolved.at;
        self.schemas.report_keys_except(
            at,
            &[&[
                "host",
                "protocol",
                "pathname",
                "description",
                "title",
                "summary",
                "variables",
                "security",
                "tags",
                "externalDocs",
                "bindings",
            ]],
            "server key",
        );
        self.report_bindings(at)?;
        let host = at.required_string("host")?;
        let protocol = at.required_string("protocol")?;
        let pathname = at.opt_string("pathname")?.unwrap_or_default();
        Ok(ServerEntry {
            server: Server {
                name: Some(name.to_owned()),
                url: format!("{}://{host}{pathname}", scheme(&protocol)),
                protocol: Some(protocol.clone()),
                description: at.opt_string("description")?,
                variables: self.server_variables(at)?,
            },
            security: self.requirements(at.get("security"))?,
            trail: resolved.trail,
            protocol,
        })
    }

    fn server_variables(&mut self, server: &At<'a>) -> Result<Vec<ServerVariable>> {
        let mut variables = Vec::new();
        for (name, entry) in server.entries_of("variables")? {
            let Some(resolved) = self.resolve(&entry)? else {
                continue;
            };
            let at = &resolved.at;
            self.schemas.report_keys_except(
                at,
                &[&["enum", "default", "description", "examples"]],
                "server variable key",
            );
            let allowed = at.strings_of("enum")?;
            let default = at.opt_string("default")?.unwrap_or_else(|| {
                self.conflict(
                    at,
                    format!("the server variable `{name}` has no default; its first allowed value was used, if any"),
                );
                allowed.first().cloned().unwrap_or_default()
            });
            variables.push(ServerVariable {
                name: name.to_owned(),
                default,
                allowed,
                description: at.opt_string("description")?,
            });
        }
        Ok(variables)
    }
}

/// The transport of a channel on a server with this protocol. `websocket` says that the channel has a
/// `ws` binding, which makes an HTTP server upgrade the connection.
pub(super) fn transport(protocol: &str, websocket: bool) -> Option<StreamTransport> {
    match protocol.to_ascii_lowercase().as_str() {
        "ws" | "wss" | "websocket" | "websockets" => Some(StreamTransport::WebSocket),
        "http" | "https" if websocket => Some(StreamTransport::WebSocket),
        "http" | "https" | "sse" | "server-sent-events" => Some(StreamTransport::ServerSentEvents),
        _ => None,
    }
}

/// The URL scheme of a protocol. The names that are no scheme do not say whether TLS is used.
fn scheme(protocol: &str) -> String {
    let protocol = protocol.to_ascii_lowercase();
    match protocol.as_str() {
        "websocket" | "websockets" => "ws".to_owned(),
        "sse" | "server-sent-events" => "http".to_owned(),
        _ => protocol,
    }
}

#[cfg(test)]
mod tests {
    use super::{scheme, transport};
    use crate::ir::StreamTransport::{ServerSentEvents, WebSocket};

    #[test]
    fn a_protocol_stands_for_one_transport_or_none() {
        for (protocol, websocket, expected) in [
            ("ws", false, Some(WebSocket)),
            ("WSS", false, Some(WebSocket)),
            ("https", false, Some(ServerSentEvents)),
            ("https", true, Some(WebSocket)),
            ("sse", false, Some(ServerSentEvents)),
            ("kafka", true, None),
            ("carrier-pigeon", false, None),
        ] {
            assert_eq!(transport(protocol, websocket), expected, "{protocol} {websocket}");
        }
    }

    #[test]
    fn a_url_never_has_the_name_of_a_protocol_that_is_no_scheme() {
        assert_eq!(scheme("server-sent-events"), "http");
        assert_eq!(scheme("websocket"), "ws");
        assert_eq!(scheme("WSS"), "wss");
        assert_eq!(scheme("kafka"), "kafka");
    }
}
