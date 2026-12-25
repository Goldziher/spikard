//! Starts and stops the apps, and runs the tools.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use rustix::process::{Pid, Resource, Rlimit, Signal, getrlimit, kill_process_group, setrlimit};

use crate::Error;
use crate::apps::{AppSpec, Language};
use crate::cgroup::{Group, Groups};
use crate::client::send;
use crate::workload::Case;

const START_TIMEOUT: Duration = Duration::from_secs(30);
const START_INTERVAL: Duration = Duration::from_millis(2);
const STOP_TIMEOUT: Duration = Duration::from_secs(10);
const STOP_INTERVAL: Duration = Duration::from_millis(20);
const LOG_TAIL_BYTES: usize = 4_096;
/// Joins the group before the app allocates anything, and then becomes the app.
const JOIN_AND_START: &str = r#"echo $$ > "$1" && shift && exec "$@""#;

/// An app that has answered a request. Dropping it kills it.
pub struct RunningApp {
    language: Language,
    child: Child,
    group: Box<dyn Group>,
    address: SocketAddr,
    startup: Duration,
    stopped: bool,
}

impl RunningApp {
    /// Start an app in a group of its own and wait for its first response, whatever that is.
    ///
    /// # Errors
    /// [`Error::App`] with the end of its log if it exits or does not answer within 30 seconds.
    pub async fn start(
        spec: &AppSpec,
        environment: &[(&str, &str)],
        groups: &dyn Groups,
        name: &str,
        probe: Case<'_>,
        log: &Path,
    ) -> Result<Self, Error> {
        let file = |source| Error::File {
            path: log.to_path_buf(),
            source,
        };
        let output = File::create(log).map_err(file)?;
        let address = free_address()?;
        let group = groups.create(name)?;
        let started = Instant::now();
        let spawned = Command::new("sh")
            .args(["-c", JOIN_AND_START, "sh"])
            .arg(group.processes_file())
            .args(&spec.command)
            .current_dir(&spec.directory)
            .env("PORT", address.port().to_string())
            .envs(environment.iter().copied())
            .stdin(Stdio::null())
            .stdout(output.try_clone().map_err(file)?)
            .stderr(output)
            .process_group(0)
            .spawn();
        let child = match spawned {
            Ok(child) => child,
            Err(error) => {
                group.remove()?;
                return Err(app_error(spec.language, &format!("cannot start: {error}"), log));
            }
        };
        let mut app = Self {
            language: spec.language,
            child,
            group,
            address,
            startup: Duration::ZERO,
            stopped: false,
        };
        while let Err(error) = send(address, probe.request(0)?).await {
            if let Ok(Some(status)) = app.child.try_wait() {
                return Err(app_error(spec.language, &format!("exited with {status}"), log));
            }
            if started.elapsed() > START_TIMEOUT {
                return Err(app_error(spec.language, &error.to_string(), log));
            }
            tokio::time::sleep(START_INTERVAL).await;
        }
        app.startup = started.elapsed();
        Ok(app)
    }

    #[must_use]
    pub const fn address(&self) -> SocketAddr {
        self.address
    }

    /// From starting the process to its first response.
    #[must_use]
    pub const fn startup(&self) -> Duration {
        self.startup
    }

    /// The process that was started, which the command of the app replaced.
    #[must_use]
    pub fn process_id(&self) -> u32 {
        self.child.id()
    }

    #[must_use]
    pub fn group(&self) -> &dyn Group {
        self.group.as_ref()
    }

    /// Ask the app to stop, and kill it if it has not after ten seconds.
    ///
    /// # Errors
    /// If it had stopped by itself, which means that it crashed, or if its group cannot be removed.
    pub async fn stop(mut self) -> Result<(), Error> {
        let crashed = self.child.try_wait().ok().flatten();
        self.signal(Signal::TERM);
        let started = Instant::now();
        while matches!(self.child.try_wait(), Ok(None)) && started.elapsed() < STOP_TIMEOUT {
            tokio::time::sleep(STOP_INTERVAL).await;
        }
        self.kill()?;
        crashed.map_or(Ok(()), |status| {
            Err(Error::App {
                language: self.language,
                message: format!("exited with {status} during the run"),
            })
        })
    }

    fn signal(&self, signal: Signal) {
        // It fails if the processes are gone, which is what the signal is for.
        let _ = kill_process_group(Pid::from_child(&self.child), signal);
    }

    fn kill(&mut self) -> Result<(), Error> {
        self.stopped = true;
        self.signal(Signal::KILL);
        // It fails if the process was already waited for.
        let _ = self.child.wait();
        self.group.remove()
    }
}

impl Drop for RunningApp {
    fn drop(&mut self) {
        if !self.stopped {
            // The error that led here is the one to report.
            let _ = self.kill();
        }
    }
}

/// Run a command to its end and return the first line it prints.
///
/// # Errors
/// [`Error::Tool`] if it cannot be run, fails or prints nothing.
pub fn output(command: &[String], directory: &Path) -> Result<String, Error> {
    let error = |message: String| Error::Tool {
        tool: command.join(" "),
        message,
    };
    // Through a shell, so that a relative path is one in `directory`.
    let output = Command::new("sh")
        .args(["-c", r#"exec "$@""#, "sh"])
        .args(command)
        .current_dir(directory)
        .stdin(Stdio::null())
        .output()
        .map_err(|source| error(source.to_string()))?;
    if !output.status.success() {
        let message = String::from_utf8_lossy(&output.stderr);
        return Err(error(format!("{}: {}", output.status, message.trim())));
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(str::to_string)
        .ok_or_else(|| error("printed nothing".to_string()))
}

/// Run a tool to its end and return all it prints.
///
/// # Errors
/// [`Error::Tool`] if it is not installed, fails or takes longer than `timeout`.
pub async fn run_tool<A: AsRef<OsStr> + Sync>(
    program: &Path,
    arguments: &[A],
    timeout: Duration,
) -> Result<Vec<u8>, Error> {
    let error = |message: String| Error::Tool {
        tool: program.display().to_string(),
        message,
    };
    let running = tokio::process::Command::new(program)
        .args(arguments)
        .stdin(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(timeout, running)
        .await
        .map_err(|_| error(format!("did not finish within {timeout:?}")))?
        .map_err(|source| error(source.to_string()))?;
    if output.status.success() {
        Ok(output.stdout)
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        Err(error(format!("{}: {}", output.status, message.trim())))
    }
}

/// Let this process and those it starts open as many files as the system allows. The usual limit of 1024 is
/// too low for the workloads with 4096 connections.
///
/// # Errors
/// If the limit cannot be changed.
pub fn raise_open_file_limit() -> Result<(), Error> {
    let maximum = getrlimit(Resource::Nofile).maximum;
    let limit = Rlimit {
        current: maximum,
        maximum,
    };
    setrlimit(Resource::Nofile, limit)
        .map_err(|error| Error::Host(format!("cannot raise the limit of open files: {error}")))
}

fn free_address() -> Result<SocketAddr, Error> {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|listener| listener.local_addr())
        .map_err(|error| Error::Host(format!("there is no free port: {error}")))
}

fn app_error(language: Language, message: &str, log: &Path) -> Error {
    let output = fs::read(log).unwrap_or_default();
    let tail = String::from_utf8_lossy(&output[output.len().saturating_sub(LOG_TAIL_BYTES)..]).into_owned();
    Error::App {
        language,
        message: format!("{message}\n{}", tail.trim()),
    }
}
