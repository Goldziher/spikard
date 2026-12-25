//! Records where the CPU time of an app goes during one workload.

use std::ffi::OsString;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::time::Duration;

use inferno::collapse::Collapse;
use inferno::collapse::perf::Folder;
use inferno::flamegraph;

use crate::Error;
use crate::apps::{AppSpec, Language};
use crate::cgroup::Groups;
use crate::oha::Oha;
use crate::process::{RunningApp, run_tool};
use crate::results::Load;
use crate::run::{LoadGenerator, verify};
use crate::workload::Case;

/// For a profiler to attach, and to write its output.
const GRACE: Duration = Duration::from_secs(120);
/// The profiler starts and ends within the load.
const LOAD_MARGIN: Duration = Duration::from_secs(2);

/// How to profile an app.
#[derive(Debug, Clone)]
pub struct Options {
    /// How long to record.
    pub duration: Duration,
    /// The oha program: a path, or a name to look up in `PATH`.
    pub oha: PathBuf,
    /// An existing directory for the flamegraph and the log of the app.
    pub output: PathBuf,
}

/// Put load on an app and record a flamegraph of it.
///
/// Rust and Node.js are profiled with `perf`, Python with `py-spy` and Ruby with `rbspy`.
///
/// # Errors
/// If the app does not answer as expected, or if the profiler fails or records nothing.
pub async fn run(app: &AppSpec, case: Case<'_>, options: &Options, groups: &dyn Groups) -> Result<PathBuf, Error> {
    let load = Load::ClosedLoop {
        concurrency: case.workload.connections.first().copied().unwrap_or(1),
    };
    let name = format!("{}-{}", app.language, case.workload.id);
    let log = options.output.join(format!("{name}.log"));
    let running = RunningApp::start(app, environment(app.language), groups, &name, case, &log).await?;
    let workload = verify(case, running.address()).await?;
    let generator = Oha {
        program: options.oha.clone(),
        duration: options.duration + LOAD_MARGIN,
        group: running.group(),
    };

    let image = options.output.join(format!("{name}.svg"));
    let record = async {
        tokio::time::sleep(LOAD_MARGIN / 2).await;
        record(app.language, running.process_id(), options.duration, &image).await
    };
    let (measurement, recorded) = tokio::join!(generator.run(&workload, load), record);
    recorded?;
    measurement?;
    running.stop().await?;
    Ok(image)
}

/// Settings an app needs for its profiler.
const fn environment(language: Language) -> &'static [(&'static str, &'static str)] {
    match language {
        // V8 writes the names of compiled functions to a file that perf reads.
        Language::TypeScript => &[("NODE_OPTIONS", "--perf-basic-prof")],
        Language::Rust | Language::Python | Language::Ruby => &[],
    }
}

async fn record(language: Language, process_id: u32, duration: Duration, image: &Path) -> Result<(), Error> {
    match language {
        Language::Rust | Language::TypeScript => {
            let data = image.with_extension("perf.data");
            let arguments = perf_arguments(process_id, duration, &data);
            run_tool(Path::new("perf"), &arguments, duration + GRACE).await?;
            let script = [OsString::from("script"), "-i".into(), data.into_os_string()];
            let samples = run_tool(Path::new("perf"), &script, GRACE).await?;
            draw(&samples, image)?;
        }
        Language::Python => {
            let arguments = py_spy_arguments(process_id, duration, image);
            run_tool(Path::new("py-spy"), &arguments, duration + GRACE).await?;
        }
        Language::Ruby => {
            let arguments = rbspy_arguments(process_id, duration, image);
            run_tool(Path::new("rbspy"), &arguments, duration + GRACE).await?;
        }
    }
    let size = fs::metadata(image).map_err(|source| Error::File {
        path: image.to_path_buf(),
        source,
    })?;
    if size.len() == 0 {
        return Err(Error::Tool {
            tool: "the profiler".to_string(),
            message: format!("{} is empty", image.display()),
        });
    }
    Ok(())
}

/// Turn the output of `perf script` into a flamegraph.
fn draw(samples: &[u8], image: &Path) -> Result<(), Error> {
    let error = |source| Error::File {
        path: image.to_path_buf(),
        source,
    };
    let mut stacks = Vec::new();
    Folder::default().collapse(samples, &mut stacks).map_err(error)?;
    let file = File::create(image).map_err(error)?;
    flamegraph::from_reader(&mut flamegraph::Options::default(), stacks.as_slice(), file).map_err(error)
}

fn perf_arguments(process_id: u32, duration: Duration, data: &Path) -> Vec<OsString> {
    let mut arguments = strings(&["record", "-F", "99", "--call-graph", "dwarf", "-p"]);
    arguments.extend([process_id.to_string().into(), OsString::from("-o"), data.into()]);
    arguments.extend(strings(&["--", "sleep"]));
    arguments.push(duration.as_secs_f64().to_string().into());
    arguments
}

fn py_spy_arguments(process_id: u32, duration: Duration, image: &Path) -> Vec<OsString> {
    let mut arguments = strings(&["record", "--format", "flamegraph", "--rate", "100", "--pid"]);
    arguments.extend([process_id.to_string().into(), OsString::from("--output"), image.into()]);
    arguments.extend([OsString::from("--duration"), whole_seconds(duration)]);
    arguments
}

fn rbspy_arguments(process_id: u32, duration: Duration, image: &Path) -> Vec<OsString> {
    let mut arguments = strings(&["record", "--format", "flamegraph", "--rate", "100", "--nonblocking"]);
    arguments.extend([
        OsString::from("--silent"),
        "--pid".into(),
        process_id.to_string().into(),
    ]);
    arguments.extend([OsString::from("--file"), image.into()]);
    arguments.extend([OsString::from("--duration"), whole_seconds(duration)]);
    arguments
}

fn strings(arguments: &[&str]) -> Vec<OsString> {
    arguments.iter().map(OsString::from).collect()
}

/// py-spy and rbspy do not accept fractions.
fn whole_seconds(duration: Duration) -> OsString {
    duration.as_secs().max(1).to_string().into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two samples as `perf script` prints them.
    const SAMPLES: &str = "\
app 100/100 1.000000:   10101010 cpu-clock:pppH:
\t    5581a0001000 handle_request+0x10 (/bench/app)
\t    5581a0002000 main+0x20 (/bench/app)

app 100/100 1.010000:   10101010 cpu-clock:pppH:
\t    5581a0003000 serialize_body+0x30 (/bench/app)
\t    5581a0002000 main+0x20 (/bench/app)

";

    #[test]
    fn should_draw_the_functions_perf_saw() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        let path = directory.path().join("rust.svg");
        draw(SAMPLES.as_bytes(), &path).expect("valid samples");
        let image = fs::read_to_string(&path).expect("the flamegraph");
        for function in ["main", "handle_request", "serialize_body"] {
            assert!(image.contains(function), "'{function}' is missing");
        }
    }

    #[test]
    fn should_not_draw_an_empty_flamegraph() {
        let directory = tempfile::tempdir().expect("a temporary directory");
        assert!(draw(b"", &directory.path().join("rust.svg")).is_err());
    }

    #[test]
    fn should_pass_the_process_and_the_output_to_each_profiler() {
        let output = Path::new("/results/profile");
        let perf = perf_arguments(42, Duration::from_millis(1_500), output);
        assert_eq!(
            perf,
            strings(&[
                "record",
                "-F",
                "99",
                "--call-graph",
                "dwarf",
                "-p",
                "42",
                "-o",
                "/results/profile",
                "--",
                "sleep",
                "1.5"
            ])
        );
        for arguments in [
            py_spy_arguments(42, Duration::from_secs(5), output),
            rbspy_arguments(42, Duration::from_secs(5), output),
        ] {
            for (name, value) in [("--pid", "42"), ("--duration", "5"), ("--format", "flamegraph")] {
                let position = arguments.iter().position(|argument| argument == name).expect(name);
                assert_eq!(arguments[position + 1], value);
            }
            assert!(arguments.contains(&output.into()));
        }
    }
}
