//! What identifies the machine and the code a result was measured on.

use std::path::Path;
use std::process::Command;

use serde::{Deserialize, Serialize};

use crate::Error;

const CPU_INFO: &str = "/proc/cpuinfo";
const MEMORY_INFO: &str = "/proc/meminfo";
const KERNEL_RELEASE: &str = "/proc/sys/kernel/osrelease";
const BYTES_PER_KIB: u64 = 1_024;

/// The machine a result was measured on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostInfo {
    pub cpu_model: String,
    pub logical_cores: usize,
    pub memory_bytes: u64,
    pub kernel: String,
}

impl HostInfo {
    /// Describe this machine from `/proc`.
    ///
    /// # Errors
    /// If `/proc` does not have the information, as on a system other than Linux.
    pub fn detect() -> Result<Self, Error> {
        Self::parse(&read(CPU_INFO)?, &read(MEMORY_INFO)?, &read(KERNEL_RELEASE)?)
    }

    fn parse(cpu_info: &str, memory_info: &str, kernel: &str) -> Result<Self, Error> {
        let memory_kib: u64 = field(memory_info, "MemTotal")
            .and_then(|value| value.strip_suffix("kB"))
            .and_then(|value| value.trim().parse().ok())
            .ok_or_else(|| Error::Host(format!("{MEMORY_INFO} has no MemTotal")))?;
        Ok(Self {
            cpu_model: cpu_model(cpu_info).ok_or_else(|| Error::Host(format!("{CPU_INFO} does not name the CPU")))?,
            logical_cores: fields(cpu_info).filter(|(name, _)| *name == "processor").count(),
            memory_bytes: memory_kib * BYTES_PER_KIB,
            kernel: kernel.trim().to_string(),
        })
    }
}

/// The commit checked out in `repository`.
///
/// # Errors
/// If git fails, or if a tracked file differs from the commit, which would then not describe the code.
pub fn commit(repository: &Path) -> Result<String, Error> {
    let changes = git(repository, &["status", "--porcelain", "--untracked-files=no"])?;
    if !changes.is_empty() {
        return Err(Error::Host(format!("{} has uncommitted changes", repository.display())));
    }
    git(repository, &["rev-parse", "HEAD"])
}

fn git(repository: &Path, arguments: &[&str]) -> Result<String, Error> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repository)
        .args(arguments)
        .output()
        .map_err(|error| Error::Host(format!("cannot run git: {error}")))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        let message = String::from_utf8_lossy(&output.stderr);
        Err(Error::Host(format!("git {}: {}", arguments.join(" "), message.trim())))
    }
}

fn read(path: &str) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|source| Error::File {
        path: path.into(),
        source,
    })
}

fn fields(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines()
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim(), value.trim()))
}

fn field<'text>(text: &'text str, name: &str) -> Option<&'text str> {
    fields(text).find(|(found, _)| *found == name).map(|(_, value)| value)
}

/// ARM kernels give the numbers of the implementer and the part instead of a name.
fn cpu_model(cpu_info: &str) -> Option<String> {
    field(cpu_info, "model name").map(str::to_string).or_else(|| {
        let implementer = field(cpu_info, "CPU implementer")?;
        let part = field(cpu_info, "CPU part")?;
        Some(format!("ARM implementer {implementer} part {part}"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const X86: &str = "processor\t: 0\nmodel name\t: AMD EPYC 9354P: 32-Core\n\nprocessor\t: 1\nmodel name\t: AMD\n";
    const ARM: &str = "processor\t: 0\nCPU implementer\t: 0x41\nCPU part\t: 0xd4f\n";
    const MEMORY: &str = "MemTotal:       65536 kB\nMemFree:        1024 kB\n";

    #[test]
    fn should_describe_an_x86_host() {
        assert_eq!(
            HostInfo::parse(X86, MEMORY, "6.18.0-generic\n").expect("complete"),
            HostInfo {
                cpu_model: "AMD EPYC 9354P: 32-Core".to_string(),
                logical_cores: 2,
                memory_bytes: 67_108_864,
                kernel: "6.18.0-generic".to_string(),
            }
        );
    }

    #[test]
    fn should_name_an_arm_cpu_by_its_part() {
        let host = HostInfo::parse(ARM, MEMORY, "6.18.0").expect("complete");
        assert_eq!(host.cpu_model, "ARM implementer 0x41 part 0xd4f");
    }

    #[test]
    fn should_not_guess_missing_information() {
        assert!(HostInfo::parse("", MEMORY, "6.18.0").is_err());
        assert!(HostInfo::parse(X86, "", "6.18.0").is_err());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn should_detect_this_host() {
        let host = HostInfo::detect().expect("/proc is readable");
        assert!(host.logical_cores > 0 && host.memory_bytes > 0 && !host.kernel.is_empty());
    }
}
