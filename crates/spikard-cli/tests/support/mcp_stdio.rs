//! A client for `spikard mcp` over stdio that checks every line the server writes.
//!
//! It reads the raw lines instead of using an MCP client, because a client may skip a line that is
//! not JSON-RPC.

use serde_json::{Value, json};
use spikard_http::mcp::PROTOCOL_REVISION;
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
    /// Capabilities that every request declares
    capabilities: Value,
    /// Answer to a request for the roots
    roots: Vec<String>,
}

#[allow(dead_code, reason = "each test binary uses a part of this module")]
impl StdioServer {
    /// Start the server for the project in `workdir`, without any tool on `PATH`, and discover it.
    pub fn start(workdir: &Path) -> Self {
        let root = workdir.to_str().expect("UTF-8 path");
        Self::spawn(workdir, &["--root", root], json!({}), Vec::new())
    }

    /// Start the server that the client configuration `.mcp.json` in `workdir` describes.
    pub fn start_from_config(workdir: &Path) -> Self {
        let text = std::fs::read_to_string(workdir.join(".mcp.json")).expect("read .mcp.json");
        let config: Value = serde_json::from_str(&text).expect(".mcp.json is JSON");
        let servers = config["mcpServers"].as_object().expect("a map of servers");
        assert_eq!(servers.len(), 1, "{config}");
        let server = &servers["spikard"];
        // A client finds the command on PATH. The test uses the binary under test, which has the same name.
        let binary = Path::new(env!("CARGO_BIN_EXE_spikard"))
            .file_stem()
            .expect("a file name");
        assert_eq!(server["command"].as_str(), binary.to_str());
        let args: Vec<&str> = server["args"]
            .as_array()
            .expect("a list of arguments")
            .iter()
            .map(|arg| arg.as_str().expect("a string"))
            .collect();
        assert_eq!(args.first(), Some(&"mcp"));
        Self::spawn(workdir, &args[1..], json!({}), Vec::new())
    }

    /// Start the server in `workdir` without a project root, for a client that names `roots`.
    pub fn start_with_client_roots(workdir: &Path, roots: Vec<String>) -> Self {
        Self::spawn(workdir, &[], json!({ "roots": {} }), roots)
    }

    /// Start the server in `workdir` without a project root, for a client that cannot name one.
    pub fn start_without_root(workdir: &Path) -> Self {
        Self::spawn(workdir, &[], json!({}), Vec::new())
    }

    fn spawn(workdir: &Path, args: &[&str], capabilities: Value, roots: Vec<String>) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_spikard"))
            .arg("mcp")
            .args(args)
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
            capabilities,
            roots,
        };
        let discovered = server.request("server/discover", &json!({}));
        assert_eq!(
            discovered["supportedVersions"],
            json!([PROTOCOL_REVISION]),
            "{discovered}"
        );
        server
    }

    /// Return the names of all tools.
    pub fn list_tools(&mut self) -> BTreeSet<String> {
        let tools = self.describe_tools();
        let names: BTreeSet<String> = tools
            .iter()
            .map(|tool| tool["name"].as_str().expect("tool name").to_string())
            .collect();
        assert_eq!(names.len(), tools.len(), "a tool is listed twice");
        names
    }

    /// Return the descriptions of all tools, with their input schemas.
    pub fn describe_tools(&mut self) -> Vec<Value> {
        let listed = self.request("tools/list", &json!({}));
        assert!(
            listed.get("nextCursor").is_none_or(Value::is_null),
            "tools/list is paged"
        );
        listed["tools"].as_array().expect("tools array").clone()
    }

    /// Call a tool and return its result document.
    pub fn call_tool(&mut self, name: &str, arguments: &Value) -> Value {
        let result = self.request("tools/call", &json!({ "name": name, "arguments": arguments }));
        assert_ne!(result["isError"], json!(true), "{name} failed: {result}");
        let document = result["structuredContent"].clone();
        assert!(document.is_object(), "{name} returned no structured content: {result}");
        document
    }

    /// Call a tool that has to fail and return the error report.
    pub fn call_tool_error(&mut self, name: &str, arguments: &Value) -> Value {
        let message = self.try_tool(name, arguments);
        let document = if message.get("error").is_some() {
            &message["error"]["data"]
        } else {
            assert_eq!(
                message["result"]["isError"],
                json!(true),
                "{name} {arguments}: {message}"
            );
            &message["result"]["structuredContent"]
        };
        assert!(
            document["error"].is_object(),
            "{name} {arguments} returned no error report: {message}"
        );
        document["error"].clone()
    }

    /// Call a tool and return the whole JSON-RPC response.
    pub fn try_tool(&mut self, name: &str, arguments: &Value) -> Value {
        self.exchange("tools/call", &json!({ "name": name, "arguments": arguments }))
    }

    fn send(&mut self, message: &Value) {
        let stdin = self.stdin.as_mut().expect("stdin is open");
        writeln!(stdin, "{message}").expect("write message");
        stdin.flush().expect("flush message");
    }

    /// Send a request and return its result.
    fn request(&mut self, method: &str, params: &Value) -> Value {
        let message = self.exchange(method, params);
        assert!(message.get("error").is_none(), "{method} {params} failed: {message}");
        message["result"].clone()
    }

    /// Send a request and return the response, after giving the server the roots if it asks for them.
    fn exchange(&mut self, method: &str, params: &Value) -> Value {
        let message = self.exchange_once(method, params);
        if message["result"]["resultType"] != "input_required" {
            return message;
        }
        let requests = message["result"]["inputRequests"]
            .as_object()
            .expect("a map of input requests");
        let roots: Vec<Value> = self.roots.iter().map(|uri| json!({ "uri": uri })).collect();
        let responses: serde_json::Map<String, Value> = requests
            .iter()
            .map(|(key, request)| {
                assert_eq!(request["method"], "roots/list", "{message}");
                (key.clone(), json!({ "roots": roots }))
            })
            .collect();
        let mut retry = params.clone();
        retry["inputResponses"] = Value::Object(responses);
        self.exchange_once(method, &retry)
    }

    /// Send a request and return the response. Every line read on the way must be JSON-RPC.
    fn exchange_once(&mut self, method: &str, params: &Value) -> Value {
        let id = self.next_id;
        self.next_id += 1;
        let mut params = params.clone();
        params["_meta"] = json!({
            "io.modelcontextprotocol/protocolVersion": PROTOCOL_REVISION,
            "io.modelcontextprotocol/clientInfo": { "name": "stdio-test", "version": "0.0.0" },
            "io.modelcontextprotocol/clientCapabilities": self.capabilities,
        });
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }));
        loop {
            let line = self
                .lines
                .recv_timeout(RESPONSE_TIMEOUT)
                .unwrap_or_else(|error| panic!("no response to {method} {params}: {error}"));
            let message = parse_json_rpc(&line);
            if message.get("method").is_some() {
                assert!(message.get("id").is_none(), "the server sent a request: {message}");
            } else if message.get("id") == Some(&json!(id)) {
                return message;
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
