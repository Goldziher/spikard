//! Keeps a load driver and the app under test on different cores.
//!
//! On shared cores the two take CPU time from each other, and a driver that lacks it looks idle.

use std::path::Path;

use crate::{Error, process};

const STATUS: &str = "/proc/self/status";
const ALLOWED_CORES: &str = "Cpus_allowed_list:";
/// Part of util-linux.
const TASKSET: &str = "taskset";
/// One core in so many is for the app. The driver compares every message, which can cost more than sending
/// it, and a run in which the driver is the limit is of no use.
const APP_SHARE: usize = 4;

/// The logical cores of the driver and those of the app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cores {
    driver: Vec<usize>,
    app: Vec<usize>,
}

impl Cores {
    /// Divide the cores this process may use. Call it before [`Cores::pin_driver`].
    ///
    /// # Errors
    /// [`Error::Host`] on a system other than Linux, which has neither the list of cores in `/proc` nor
    /// `taskset`, if there are fewer than two cores, or if the kernel does not list them.
    pub fn detect() -> Result<Self, Error> {
        if !cfg!(target_os = "linux") {
            return Err(Error::Host(
                "the load driver and the app can be pinned to cores only on Linux".to_string(),
            ));
        }
        let status = std::fs::read_to_string(STATUS).map_err(|source| Error::File {
            path: STATUS.into(),
            source,
        })?;
        let allowed = status
            .lines()
            .find_map(|line| line.strip_prefix(ALLOWED_CORES))
            .and_then(parse)
            .ok_or_else(|| Error::Host(format!("{STATUS} does not list the cores of this process")))?;
        Self::divide(allowed)
    }

    fn divide(mut cores: Vec<usize>) -> Result<Self, Error> {
        if cores.len() < 2 {
            return Err(Error::Host(
                "the load driver and the app need a core each, and there is only one".to_string(),
            ));
        }
        let app = cores.split_off(cores.len() - (cores.len() / APP_SHARE).max(1));
        Ok(Self { driver: cores, app })
    }

    /// How many cores the app has.
    #[must_use]
    pub const fn app_count(&self) -> usize {
        self.app.len()
    }

    /// Move every thread of this process to the cores of the driver. Later threads start there too.
    ///
    /// # Errors
    /// [`Error::Tool`] if `taskset` is not installed or fails.
    pub fn pin_driver(&self) -> Result<(), Error> {
        pin(std::process::id(), &self.driver)
    }

    /// The command that starts an app on its cores and then becomes the app.
    #[must_use]
    pub fn pin_app(&self, command: &[String]) -> Vec<String> {
        [TASKSET.to_string(), "--cpu-list".to_string(), list(&self.app)]
            .into_iter()
            .chain(command.iter().cloned())
            .collect()
    }
}

fn pin(process: u32, cores: &[usize]) -> Result<(), Error> {
    let command = [
        TASKSET,
        "--all-tasks",
        "--cpu-list",
        "--pid",
        &list(cores),
        &process.to_string(),
    ]
    .map(str::to_string);
    process::output(&command, Path::new("/")).map(|_| ())
}

fn list(cores: &[usize]) -> String {
    cores.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")
}

/// Read a list such as `0-3,8`.
fn parse(list: &str) -> Option<Vec<usize>> {
    let mut cores = Vec::new();
    for part in list.trim().split(',') {
        let (start, end) = part.split_once('-').unwrap_or((part, part));
        cores.extend(start.parse::<usize>().ok()?..=end.parse().ok()?);
    }
    Some(cores)
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn allowed(process: u32) -> Vec<usize> {
        let status = std::fs::read_to_string(format!("/proc/{process}/status")).expect("a running process");
        status
            .lines()
            .find_map(|line| line.strip_prefix(ALLOWED_CORES))
            .and_then(parse)
            .expect("a list of cores")
    }

    /// The cores of this host, or `None` on a system other than Linux once it has refused to list them.
    fn detected() -> Option<Cores> {
        match Cores::detect() {
            Ok(cores) if cfg!(target_os = "linux") => Some(cores),
            Err(Error::Host(message)) if !cfg!(target_os = "linux") => {
                assert!(message.contains("only on Linux"), "{message}");
                None
            }
            other => panic!("expected cores on Linux and a refusal elsewhere, got {other:?}"),
        }
    }

    #[test]
    fn should_read_ranges_and_single_cores() {
        assert_eq!(parse("\t0-3,8\n"), Some(vec![0, 1, 2, 3, 8]));
        assert_eq!(parse("5"), Some(vec![5]));
        assert_eq!(parse(""), None);
        assert_eq!(parse("0-x"), None);
    }

    #[test]
    fn should_give_no_core_to_both() {
        for (count, app) in [(2, 1), (4, 1), (8, 2), (64, 16)] {
            let cores = Cores::divide((0..count).collect()).expect("enough cores");
            assert_eq!(cores.app_count(), app);
            let all: Vec<usize> = cores.driver.iter().chain(&cores.app).copied().collect();
            assert_eq!(all, (0..count).collect::<Vec<_>>());
        }
        assert!(matches!(Cores::divide(vec![0]), Err(Error::Host(_))));
    }

    #[test]
    fn should_start_the_app_on_its_cores() {
        let Some(cores) = detected() else {
            return;
        };
        let command = ["grep", ALLOWED_CORES, STATUS].map(str::to_string);
        let line = process::output(&cores.pin_app(&command), Path::new("/")).expect("taskset is installed");
        assert_eq!(line.strip_prefix(ALLOWED_CORES).and_then(parse), Some(cores.app));
    }

    #[test]
    fn should_move_a_running_process() {
        // Not this process, whose other tests need their cores.
        let Some(cores) = detected() else {
            return;
        };
        let mut child = Command::new("sleep").arg("30").spawn().expect("a process");
        let result = pin(child.id(), &cores.driver);
        let pinned = allowed(child.id());
        child.kill().expect("the process still runs");
        child.wait().expect("the process was killed");
        result.expect("taskset is installed");
        assert_eq!(pinned, cores.driver);
    }
}
