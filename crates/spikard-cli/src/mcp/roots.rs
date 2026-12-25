//! The project root that an MCP client names.

use crate::workspace::{Workspace, WorkspaceError};
use rmcp::RoleServer;
use rmcp::service::Peer;
use std::path::PathBuf;
use std::time::Duration;
use tokio::sync::Notify;

/// How long a client that supports roots may take to name them.
const ROOTS_TIMEOUT: Duration = Duration::from_secs(30);

/// Ask the client for its roots and use the first one that is a directory on this machine.
///
/// The request goes out after `initialized`, because the protocol allows none before it.
///
/// # Errors
///
/// Returns an error if the client does not support roots, does not answer or names no usable directory.
/// There is no fallback to the working directory, which belongs to whatever started the server.
#[allow(
    deprecated,
    reason = "SEP-2577 deprecates roots, and clients still use them to name the project"
)]
pub async fn workspace_of_client(peer: &Peer<RoleServer>, initialized: &Notify) -> Result<Workspace, WorkspaceError> {
    let no_root = || WorkspaceError::NoProjectRoot {
        start: std::env::current_dir().unwrap_or_default(),
    };
    let supports_roots = peer
        .peer_info()
        .is_some_and(|client| client.capabilities.roots.is_some());
    if !supports_roots {
        return Err(no_root());
    }

    let request = async {
        initialized.notified().await;
        peer.list_roots().await
    };
    let roots = match tokio::time::timeout(ROOTS_TIMEOUT, request).await {
        Ok(Ok(result)) => result.roots,
        Ok(Err(error)) => {
            tracing::warn!(%error, "the client did not list its roots");
            return Err(no_root());
        }
        Err(_) => {
            tracing::warn!("the client did not list its roots in time");
            return Err(no_root());
        }
    };
    roots
        .iter()
        .filter_map(|root| path_of_file_uri(&root.uri))
        .find_map(|path| Workspace::at(&path).ok())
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
