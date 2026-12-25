//! Runs an example on a free port and calls it over HTTP.

use serde_json::Value;
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use ureq::http::{HeaderMap, Response};
use ureq::{Agent, Body};

pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const STARTUP_TIMEOUT: Duration = Duration::from_secs(20);
const POLL_INTERVAL: Duration = Duration::from_millis(50);
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);

/// A running example. Dropping it stops the process.
pub struct Server {
    process: Child,
    port: u16,
    agent: Agent,
}

/// The parts of a response that the tests check.
pub struct Reply {
    pub status: u16,
    pub body: String,
    headers: HeaderMap,
}

impl Reply {
    pub fn json(&self) -> TestResult<Value> {
        serde_json::from_str(&self.body).map_err(|error| format!("{error} in body {:?}", self.body).into())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }

    fn read(mut response: Response<Body>) -> TestResult<Self> {
        Ok(Self {
            status: response.status().as_u16(),
            body: response.body_mut().read_to_string()?,
            headers: response.headers().clone(),
        })
    }
}

impl Server {
    pub fn start(binary: &str, env: &[(&str, &str)]) -> TestResult<Self> {
        let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?.local_addr()?.port();
        let process = Command::new(binary)
            .envs(env.iter().copied())
            .env("SPIKARD_SERVER_PORT", port.to_string())
            .spawn()?;
        let agent = Agent::new_with_config(
            Agent::config_builder()
                .http_status_as_error(false)
                .proxy(None)
                .timeout_global(Some(REQUEST_TIMEOUT))
                .build(),
        );
        let mut server = Self { process, port, agent };
        server.wait_until_ready()?;
        Ok(server)
    }

    pub const fn port(&self) -> u16 {
        self.port
    }

    pub fn get(&self, path: &str, headers: &[(&str, &str)]) -> TestResult<Reply> {
        Reply::read(self.open(path, headers)?)
    }

    pub fn delete(&self, path: &str) -> TestResult<Reply> {
        Reply::read(self.agent.delete(self.url(path)).call()?)
    }

    pub fn post(&self, path: &str, json: &str) -> TestResult<Reply> {
        let request = self
            .agent
            .post(self.url(path))
            .header("content-type", "application/json");
        Reply::read(request.send(json)?)
    }

    /// Send a GET request and return the response before its body is read.
    pub fn open(&self, path: &str, headers: &[(&str, &str)]) -> TestResult<Response<Body>> {
        let mut request = self.agent.get(self.url(path));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        Ok(request.call()?)
    }

    fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    fn wait_until_ready(&mut self) -> TestResult {
        let deadline = Instant::now() + STARTUP_TIMEOUT;
        while Instant::now() < deadline {
            if let Some(status) = self.process.try_wait()? {
                return Err(format!("the example exited before it was ready: {status}").into());
            }
            if TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)).is_ok() {
                return Ok(());
            }
            std::thread::sleep(POLL_INTERVAL);
        }
        Err("the example did not start in time".into())
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

/// A value for a secret that exists only during one test.
pub fn throwaway_secret() -> TestResult<String> {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    Ok(format!("{nanos:040x}{call:08x}"))
}
