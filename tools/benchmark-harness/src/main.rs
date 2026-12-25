//! `mise run bench:overhead`, `mise run bench:profile`, the stream workloads, the smoke test of the apps
//! and the results page.

#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "the results and errors of a command are for the terminal"
)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use benchmark_harness::apps::{AppSet, Language};
use benchmark_harness::cgroup::{DelegatedCgroup, Unmeasured};
use benchmark_harness::cores::Cores;
use benchmark_harness::host::HostInfo;
use benchmark_harness::overhead::IncompletePolicy;
use benchmark_harness::results::{ResultFile, Run};
use benchmark_harness::workload::WorkloadSuite;
use benchmark_harness::{Error, overhead, page, process, profile, smoke, stream};
use clap::{Args, Parser, Subcommand, ValueEnum};

#[derive(Parser)]
#[command(about = "Runs the shared HTTP workloads against the Spikard benchmark apps")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Compare the Python, TypeScript and Ruby apps with the Rust app
    Overhead(OverheadArguments),
    /// Run the SSE, WebSocket and JSON-RPC workloads against the apps that serve them
    Streams(StreamArguments),
    /// Record a flamegraph of one app during a workload
    Profile(ProfileArguments),
    /// Check every response of every app and put load on each, without recording numbers
    Smoke(SmokeArguments),
    /// Render the tables of the docs page from the published result files, and check the page itself
    Page(PageArguments),
    /// Print the noise floor from the result files of two runs of the same apps
    NoiseFloor {
        /// Pairs of files: the first and the second run of an app, then those of the next
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Leave out what has fewer than five valid runs in either file of a pair, and list it
        #[arg(long)]
        allow_incomplete: bool,
    },
}

#[derive(Args)]
struct CommonArguments {
    /// The file that lists the benchmark apps
    #[arg(long, default_value = "e2e/bench/apps.json")]
    apps: PathBuf,
    /// The oha program
    #[arg(long, default_value = "oha")]
    oha: PathBuf,
    /// How many seconds each run takes
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u64).range(1..))]
    duration: u64,
}

#[derive(Args)]
struct OverheadArguments {
    #[command(flatten)]
    common: CommonArguments,
    /// Run only this workload; may be repeated
    #[arg(long = "workload")]
    workloads: Vec<String>,
    /// How often each workload is run after the warm-up
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(5..))]
    runs: u8,
    /// A noise floor measured on this host, as printed by `noise-floor`
    #[arg(long)]
    noise_floor: Option<PathBuf>,
    /// Succeed although some results have fewer than five valid runs, and list them. An app without any complete
    /// result still fails
    #[arg(long)]
    allow_incomplete: bool,
    /// The directory to make the directory of this run in
    #[arg(long, default_value = "benchmark-results/overhead")]
    output: PathBuf,
}

#[derive(Args)]
struct StreamArguments {
    /// The file that lists the benchmark apps; it may lack an app for some languages
    #[arg(long, default_value = "tools/benchmark-harness/stream-apps.json")]
    apps: PathBuf,
    /// Run only this workload; may be repeated
    #[arg(long = "workload")]
    workloads: Vec<String>,
    /// How often each workload is run, each time against a new process of the app
    #[arg(long, default_value_t = 5, value_parser = clap::value_parser!(u8).range(5..))]
    runs: u8,
    /// How many seconds a WebSocket or JSON-RPC run takes
    #[arg(long, default_value_t = 10, value_parser = clap::value_parser!(u64).range(1..))]
    duration: u64,
    /// The directory to make the directory of this run in
    #[arg(long, default_value = "benchmark-results/streams")]
    output: PathBuf,
}

#[derive(Args)]
struct ProfileArguments {
    #[command(flatten)]
    common: CommonArguments,
    #[arg(long)]
    lang: LanguageArgument,
    #[arg(long, default_value = "json-echo-1kb")]
    workload: String,
    #[arg(long, default_value = "benchmark-results/profile")]
    output: PathBuf,
}

#[derive(Args)]
struct SmokeArguments {
    #[command(flatten)]
    common: CommonArguments,
    /// The workload to put load on; the warm-up and the run take `--duration` each
    #[arg(long, default_value = "json-echo-1kb")]
    workload: String,
    #[arg(long, default_value = "benchmark-results/smoke")]
    output: PathBuf,
}

#[derive(Args)]
struct PageArguments {
    /// The directory of the published result files
    #[arg(long, default_value = page::RESULTS)]
    results: PathBuf,
    /// The directory of the page that includes the tables
    #[arg(long, default_value = "docs")]
    docs: PathBuf,
}

#[derive(Clone, Copy, ValueEnum)]
enum LanguageArgument {
    Rust,
    Python,
    #[value(name = "typescript", alias = "node")]
    TypeScript,
    Ruby,
}

impl From<LanguageArgument> for Language {
    fn from(argument: LanguageArgument) -> Self {
        match argument {
            LanguageArgument::Rust => Self::Rust,
            LanguageArgument::Python => Self::Python,
            LanguageArgument::TypeScript => Self::TypeScript,
            LanguageArgument::Ruby => Self::Ruby,
        }
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    let result = match Cli::parse().command {
        Command::Overhead(arguments) => compare(arguments).await,
        Command::Streams(arguments) => run_streams(arguments).await,
        Command::Profile(arguments) => record(arguments).await,
        Command::Smoke(arguments) => check(arguments).await,
        Command::Page(arguments) => render(&arguments),
        Command::NoiseFloor {
            files,
            allow_incomplete,
        } => print_noise_floor(&files, allow_incomplete),
    };
    match result {
        Ok(code) => code,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn compare(arguments: OverheadArguments) -> Result<ExitCode, Error> {
    let policy = if arguments.allow_incomplete {
        IncompletePolicy::Accept
    } else {
        IncompletePolicy::Refuse
    };
    let apps = AppSet::read(&arguments.common.apps)?;
    let suite = WorkloadSuite::bundled()?;
    let noise_floor = arguments
        .noise_floor
        .map(|path| Ok::<_, Error>(serde_json::from_str(&read(&path)?)?))
        .transpose()?;
    let origin = overhead::Origin {
        run: Run::current(Path::new("."))?,
        host: HostInfo::detect()?,
        noise_floor,
    };
    let options = overhead::Options {
        workloads: arguments.workloads,
        runs: arguments.runs.into(),
        duration: Duration::from_secs(arguments.common.duration),
        oha: arguments.common.oha,
        output: create(&arguments.output.join(&origin.run.id))?,
    };
    process::raise_open_file_limit()?;
    let groups = DelegatedCgroup::enter()?;

    let files = overhead::run(&apps, &suite, &options, &groups, &origin).await?;
    println!("{}", overhead::tables(&files));
    println!("{} apps ran. Results: {}", files.len(), options.output.display());

    print_incomplete(&overhead::accept(&files, policy)?);
    Ok(ExitCode::SUCCESS)
}

/// One line for each. `bench-overhead.yaml` finds them by the prefix.
fn print_incomplete(results: &[String]) {
    for result in results {
        eprintln!("incomplete: {result}");
    }
}

async fn run_streams(arguments: StreamArguments) -> Result<ExitCode, Error> {
    let apps = AppSet::read_available(&arguments.apps)?;
    let origin = overhead::Origin {
        run: Run::current(Path::new("."))?,
        host: HostInfo::detect()?,
        noise_floor: None,
    };
    let options = stream::Options {
        workloads: arguments.workloads,
        runs: arguments.runs.into(),
        duration: Duration::from_secs(arguments.duration),
        cores: Cores::detect()?,
        output: create(&arguments.output.join(&origin.run.id))?,
    };
    process::raise_open_file_limit()?;
    let groups = DelegatedCgroup::enter()?;

    options.cores.pin_driver()?;
    let file = stream::run(&apps, &options, &groups, &origin).await?;
    println!("{}", stream::table(&file));
    println!(
        "{} results, {} not supported: {}",
        file.results.len(),
        file.not_supported.len(),
        options.output.display()
    );

    let incomplete = stream::incomplete(&file);
    if incomplete.is_empty() {
        return Ok(ExitCode::SUCCESS);
    }
    eprintln!("error: fewer than five valid runs:\n{}", incomplete.join("\n"));
    Ok(ExitCode::FAILURE)
}

async fn record(arguments: ProfileArguments) -> Result<ExitCode, Error> {
    let language = Language::from(arguments.lang);
    let apps = AppSet::read(&arguments.common.apps)?;
    let app = apps.get(language).ok_or_else(|| Error::App {
        language,
        message: "is not listed".to_string(),
    })?;
    let suite = WorkloadSuite::bundled()?;
    let case = suite
        .case(&arguments.workload)
        .ok_or(Error::UnknownWorkload(arguments.workload))?;
    let options = profile::Options {
        duration: Duration::from_secs(arguments.common.duration),
        oha: arguments.common.oha,
        output: create(&arguments.output)?,
    };
    process::raise_open_file_limit()?;
    let groups = DelegatedCgroup::enter()?;

    let image = profile::run(app, case, &options, &groups).await?;
    println!("Flamegraph: {}", image.display());
    Ok(ExitCode::SUCCESS)
}

async fn check(arguments: SmokeArguments) -> Result<ExitCode, Error> {
    let apps = AppSet::read(&arguments.common.apps)?;
    let suite = WorkloadSuite::bundled()?;
    let options = smoke::Options {
        workload: arguments.workload,
        duration: Duration::from_secs(arguments.common.duration),
        oha: arguments.common.oha,
        output: create(&arguments.output)?,
    };
    process::raise_open_file_limit()?;

    let passed = smoke::run(&apps, &suite, &options, &Unmeasured::new()?).await?;
    println!("{passed} apps passed the smoke test");
    Ok(ExitCode::SUCCESS)
}

fn render(arguments: &PageArguments) -> Result<ExitCode, Error> {
    let page = page::build(&arguments.results, &arguments.docs, Path::new(page::OUTPUT))?;
    println!(
        "Rendered {} result files to {}. Checked {} source pages.",
        page.result_files,
        page::OUTPUT,
        page.sources
    );
    Ok(ExitCode::SUCCESS)
}

fn print_noise_floor(files: &[PathBuf], allow_incomplete: bool) -> Result<ExitCode, Error> {
    let (pairs, []) = files.as_chunks::<2>() else {
        return Err(Error::NoiseFloor("the number of files is odd"));
    };
    let mut pairs = pairs
        .iter()
        .map(|[first, second]| Ok((ResultFile::parse(&read(first)?)?, ResultFile::parse(&read(second)?)?)))
        .collect::<Result<Vec<_>, Error>>()?;
    if allow_incomplete {
        for (first, second) in &mut pairs {
            print_incomplete(&first.remove_incomplete(second)?);
        }
    }
    let noise_floor = ResultFile::noise_floor(&pairs)?;
    println!("{}", serde_json::to_string_pretty(&noise_floor)?);
    Ok(ExitCode::SUCCESS)
}

/// Make a directory and return its absolute path, because the apps run in other directories.
fn create(directory: &Path) -> Result<PathBuf, Error> {
    std::fs::create_dir_all(directory)
        .and_then(|()| directory.canonicalize())
        .map_err(|source| Error::File {
            path: directory.to_path_buf(),
            source,
        })
}

fn read(path: &Path) -> Result<String, Error> {
    std::fs::read_to_string(path).map_err(|source| Error::File {
        path: path.to_path_buf(),
        source,
    })
}
