//! A client for `spikard mcp` over stdio that checks every line the server writes.
//!
//! It reads the raw lines instead of using an MCP client, because a client may skip a line that is
//! not JSON-RPC.

use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

const RESPONSE_TIMEOUT: Duration = Duration::from_secs(60);

/// A `spikard mcp` process whose stdout is read line by line.
pub struct StdioServer {
    child: Child,
    stdin: Option<ChildStdin>,
    lines: Receiver<String>,
    next_id: u64,
}

impl StdioServer {
    /// Start the server in `workdir`, without any tool on `PATH`, and complete the handshake.
    pub fn start(workdir: &Path) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spikard"))
            .arg("mcp")
            .current_dir(workdir)
            .env("PATH", "")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("spikard mcp should start");
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout is piped");
        let (sender, lines) = channel();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let line = line.expect("stdout should be UTF-8");
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        let mut server = Self {
            child,
            stdin,
            lines,
            next_id: 1,
        };
        server.request(
            "initialize",
            &json!({
                "protocolVersion": "2025-06-18",
                "capabilities": {},
                "clientInfo": { "name": "stdio-test", "version": "0.0.0" }
            }),
        );
        server.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
        server
    }

    /// Return the names of all tools.
    pub fn list_tools(&mut self) -> BTreeSet<String> {
        let listed = self.request("tools/list", &json!({}));
        assert!(
            listed.get("nextCursor").is_none_or(Value::is_null),
            "tools/list is paged"
        );
        let tools = listed["tools"].as_array().expect("tools array");
        let names: BTreeSet<String> = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name").to_string())
            .collect();
        assert_eq!(names.len(), tools.len(), "a tool is listed twice");
        names
    }

    /// Call a tool and return its result document.
    pub fn call_tool(&mut self, name: &str, arguments: &Value) -> Value {
        let result = self.request("tools/call", &json!({ "name": name, "arguments": arguments }));
        assert_ne!(result["isError"], json!(true), "{name} failed: {result}");
        let document = result["structuredContent"].clone();
        assert!(document.is_object(), "{name} returned no structured content: {result}");
        document
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").expect("write message");
        stdin.flush().expect("flush message");
    }

    /// Send a request and return its result. Every line read on the way must be JSON-RPC.
    fn request(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .lines
                .recv_timeout(RESPONSE_TIMEOUT)
                .unwrap_or_else(|error| panic!("no response to {method} {params}: {error}"));
            let message = parse_json_rpc(&line);
            if message.get("id") == Some(&json!(id)) {
                assert!(message.get("error").is_none(), "{method} {params} failed: {message}");
                return message["result"].clone();
            }
        }
    }

    /// Close stdin, let the server exit, and check the lines it still wrote.
    pub fn finish(mut self) {
        drop(self.stdin.take());
        while let Ok(line) = self.lines.recv_timeout(RESPONSE_TIMEOUT) {
            parse_json_rpc(&line);
        }
        self.child.wait().expect("server should exit");
    }
}

impl Drop for StdioServer {
    fn drop(&mut self) {
        // ~keep Reached with a running process only when an assertion failed.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_json_rpc(line: &str) -> Value {
    let message: Value =
        serde_json::from_str(line).unwrap_or_else(|error| panic!("stdout line is not JSON ({error}): {line:?}"));
    assert_eq!(message["jsonrpc"], "2.0", "stdout line is not JSON-RPC: {line:?}");
    message
}
