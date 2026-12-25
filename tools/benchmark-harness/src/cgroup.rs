//! CPU time and memory of an app, read from a cgroup of its own.
//!
//! Adding up the resident memory of processes counts shared pages once for each of them. The kernel counts
//! every page of a cgroup once, and includes all processes the app starts.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use crate::Error;

const MOUNT: &str = "/sys/fs/cgroup";
const OWN_GROUPS: &str = "/proc/self/cgroup";
/// How long the kernel may take to let go of the processes of a killed group.
const REMOVE_TIMEOUT: Duration = Duration::from_secs(5);
const REMOVE_INTERVAL: Duration = Duration::from_millis(10);

/// What the processes of a group have used since it was created.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Usage {
    pub cpu_time: Duration,
    /// The highest amount at any time. It includes the page cache and socket buffers of the group.
    pub peak_memory_bytes: u64,
    /// The amount at this moment, of the same kinds of memory.
    pub memory_bytes: u64,
}

/// Creates a group for each app.
pub trait Groups: Send + Sync {
    /// Create an empty group.
    ///
    /// # Errors
    /// If the group cannot be created.
    fn create(&self, name: &str) -> Result<Box<dyn Group>, Error>;
}

/// The processes of one app.
pub trait Group: Send + Sync {
    /// The file a process writes its number to in order to join.
    fn processes_file(&self) -> PathBuf;

    /// What the group has used.
    ///
    /// # Errors
    /// If the kernel does not report it.
    fn usage(&self) -> Result<Usage, Error>;

    /// Kill what is left in the group and remove it.
    ///
    /// # Errors
    /// If it cannot be removed.
    fn remove(&self) -> Result<(), Error>;
}

/// The cgroup v2 this process was started in, which must be its own to divide.
#[derive(Debug)]
pub struct DelegatedCgroup {
    path: PathBuf,
}

impl DelegatedCgroup {
    /// Prepare the cgroup of this process for groups with memory accounting. Call it once, first.
    ///
    /// The kernel allows no processes next to groups with controllers, so this process moves to a group of
    /// its own.
    ///
    /// # Errors
    /// [`Error::Cgroup`] if the host has no cgroup v2, if the cgroup belongs to someone else, or if other
    /// processes are in it. `systemd-run --user --scope --property=Delegate=yes` gives a command its own.
    pub fn enter() -> Result<Self, Error> {
        if !Path::new(MOUNT).join("cgroup.controllers").exists() {
            return Err(Error::Cgroup(format!("{MOUNT} is not a cgroup v2 hierarchy")));
        }
        let groups = read(Path::new(OWN_GROUPS))?;
        let own = own_group(&groups).ok_or_else(|| Error::Cgroup(format!("{OWN_GROUPS} names no cgroup v2")))?;
        let path = Path::new(MOUNT).join(own.trim_start_matches('/'));

        // Only the root of the hierarchy has no type, and only there may processes stay.
        if path.join("cgroup.type").exists() {
            let harness = path.join("harness");
            fs::create_dir(&harness).map_err(|error| cannot("create", &harness, &error))?;
            write(&harness.join("cgroup.procs"), "0")?;
        }
        write(&path.join("cgroup.subtree_control"), "+memory")?;
        Ok(Self { path })
    }
}

impl Groups for DelegatedCgroup {
    fn create(&self, name: &str) -> Result<Box<dyn Group>, Error> {
        let path = self.path.join(name);
        fs::create_dir(&path).map_err(|error| cannot("create", &path, &error))?;
        Ok(Box::new(AppCgroup { path }))
    }
}

struct AppCgroup {
    path: PathBuf,
}

impl Group for AppCgroup {
    fn processes_file(&self) -> PathBuf {
        self.path.join("cgroup.procs")
    }

    fn usage(&self) -> Result<Usage, Error> {
        let statistics = read(&self.path.join("cpu.stat"))?;
        let peak = read(&self.path.join("memory.peak"))?;
        let current = read(&self.path.join("memory.current"))?;
        parse_usage(&statistics, &peak, &current).ok_or_else(|| {
            Error::Cgroup(format!(
                "cannot read the usage of {}: cpu.stat is {statistics:?}, memory.peak is {peak:?}, \
                 memory.current is {current:?}",
                self.path.display()
            ))
        })
    }

    fn remove(&self) -> Result<(), Error> {
        write(&self.path.join("cgroup.kill"), "1")?;
        let started = Instant::now();
        loop {
            match fs::remove_dir(&self.path) {
                Ok(()) => return Ok(()),
                Err(error) if error.kind() == ErrorKind::ResourceBusy && started.elapsed() < REMOVE_TIMEOUT => {
                    std::thread::sleep(REMOVE_INTERVAL);
                }
                Err(error) => return Err(cannot("remove", &self.path, &error)),
            }
        }
    }
}

/// Groups without accounting, for runs that record no CPU time and memory. They need no cgroup.
///
/// The apps are still stopped with all their processes, because each has a process group of its own.
#[derive(Debug)]
pub struct Unmeasured {
    directory: TempDir,
}

impl Unmeasured {
    /// Make a directory for the files the apps write their process numbers to.
    ///
    /// # Errors
    /// If there is no temporary directory.
    pub fn new() -> Result<Self, Error> {
        let directory = tempfile::tempdir().map_err(|error| Error::Host(format!("no temporary directory: {error}")))?;
        Ok(Self { directory })
    }
}

impl Groups for Unmeasured {
    fn create(&self, name: &str) -> Result<Box<dyn Group>, Error> {
        let path = self.directory.path().join(name);
        Ok(Box::new(UnmeasuredGroup { path }))
    }
}

struct UnmeasuredGroup {
    path: PathBuf,
}

impl Group for UnmeasuredGroup {
    fn processes_file(&self) -> PathBuf {
        self.path.clone()
    }

    fn usage(&self) -> Result<Usage, Error> {
        Ok(Usage {
            cpu_time: Duration::ZERO,
            peak_memory_bytes: 0,
            memory_bytes: 0,
        })
    }

    fn remove(&self) -> Result<(), Error> {
        Ok(())
    }
}

/// The v2 entry of `/proc/self/cgroup`. The others are those of cgroup v1.
fn own_group(groups: &str) -> Option<&str> {
    groups.lines().find_map(|line| line.strip_prefix("0::"))
}

fn parse_usage(cpu_statistics: &str, peak_memory: &str, memory: &str) -> Option<Usage> {
    let cpu_time = cpu_statistics
        .lines()
        .find_map(|line| line.strip_prefix("usage_usec "))?
        .parse()
        .ok()?;
    Some(Usage {
        cpu_time: Duration::from_micros(cpu_time),
        peak_memory_bytes: peak_memory.trim().parse().ok()?,
        memory_bytes: memory.trim().parse().ok()?,
    })
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|error| cannot("read", path, &error))
}

fn write(path: &Path, value: &str) -> Result<(), Error> {
    fs::write(path, value).map_err(|error| cannot("write", path, &error))
}

fn cannot(action: &str, path: &Path, error: &std::io::Error) -> Error {
    Error::Cgroup(format!("cannot {action} {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_find_the_v2_group_among_v1_groups() {
        let groups = "4:memory:/docker/abc\n1:cpu:/\n0::/user.slice/bench.scope\n";
        assert_eq!(own_group(groups), Some("/user.slice/bench.scope"));
        assert_eq!(own_group("4:memory:/docker/abc\n"), None);
    }

    #[test]
    fn should_read_the_total_cpu_time_and_the_memory() {
        let statistics = "usage_usec 2500000\nuser_usec 2000000\nsystem_usec 500000\n";
        assert_eq!(
            parse_usage(statistics, "33554432\n", "16777216\n"),
            Some(Usage {
                cpu_time: Duration::from_millis(2_500),
                peak_memory_bytes: 33_554_432,
                memory_bytes: 16_777_216,
            })
        );
    }

    #[test]
    fn should_not_report_zero_for_missing_accounting() {
        assert_eq!(parse_usage("user_usec 1\n", "1\n", "1\n"), None);
        assert_eq!(parse_usage("usage_usec 1\n", "", "1\n"), None);
        assert_eq!(parse_usage("usage_usec 1\n", "1\n", ""), None);
    }
}
