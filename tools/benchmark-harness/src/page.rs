//! Renders the tables of `docs/benchmarks.md` from the published result files.
//!
//! The page includes what [`build`] writes, so that a number on it can only come from a result file.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::Error;
use crate::apps::{FRAMEWORK, Language};
use crate::results::{Load, ResultFile, WorkloadResult};
use crate::statistics::{Ratio, Spread, Verdict};
use crate::workload::Category;

/// The directory of the published result files, one for each app of a single run.
pub const RESULTS: &str = "testing_data/bench/published";
/// The rendered tables. The docs page includes this path, which git ignores.
pub const OUTPUT: &str = "benchmark-results/page/results.md";

const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
const README: &str = "README.md";
/// The source pages are `benchmarks*.md`, and this one includes the tables.
const SOURCE_PREFIX: &str = "benchmarks";
const RESULTS_PAGE: &str = "benchmarks.md";
/// Units that make a number a result.
const UNITS: [&str; 29] = [
    "%",
    "percent",
    "x",
    "×",
    "times",
    "rps",
    "req/s",
    "requests/s",
    "requests per second",
    "ns",
    "us",
    "µs",
    "μs",
    "ms",
    "s",
    "microseconds",
    "milliseconds",
    "seconds",
    "microsecond",
    "millisecond",
    "second",
    "kb",
    "kib",
    "mb",
    "mib",
    "gb",
    "gib",
    "bytes",
    // After the units that begin with it.
    "requests",
];
const NO_RESULT: &str = "no result";
const BYTES_PER_MIB: f64 = 1_048_576.0;
const BYTES_PER_GIB: f64 = 1_073_741_824.0;
const SECONDS_PER_DAY: u64 = 86_400;
const SHORT_SHA: usize = 12;
/// Reading a number from JSON may change its last digit.
const TOLERANCE: f64 = 1e-9;

/// What [`build`] examined.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Built {
    pub result_files: usize,
    pub sources: usize,
}

/// The result files of one run, checked to be fit for publication.
#[derive(Debug, Clone, PartialEq)]
pub struct Publication {
    files: BTreeMap<Language, ResultFile>,
}

/// Check the source pages in `docs`, read the files in `results` and write the tables to `output`.
///
/// # Errors
/// As for [`check_sources`] and [`Publication::read`], or if the output cannot be written. Then there is
/// no output, not even an older one.
pub fn build(results: &Path, docs: &Path, output: &Path) -> Result<Built, Error> {
    let at_output = |source| Error::File {
        path: output.to_path_buf(),
        source,
    };
    match fs::remove_file(output) {
        Err(error) if error.kind() != ErrorKind::NotFound => return Err(at_output(error)),
        _ => {}
    }
    let sources = check_sources(docs)?;
    let publication = Publication::read(results)?;
    if let Some(directory) = output.parent() {
        fs::create_dir_all(directory).map_err(at_output)?;
    }
    fs::write(output, render(publication.as_ref())).map_err(at_output)?;
    Ok(Built {
        result_files: publication.map_or(0, |publication| publication.files.len()),
        sources,
    })
}

/// Check that no result is typed by hand in `benchmarks*.md`, and return how many pages that are.
///
/// # Errors
/// If there is a number with a unit or a table with a number in one of them, or if `benchmarks.md` does not
/// include [`OUTPUT`].
pub fn check_sources(docs: &Path) -> Result<usize, Error> {
    let mut problems = Vec::new();
    let mut includes_tables = false;
    let mut sources = 0;
    let include = format!("--8<-- \"{OUTPUT}\"");
    for path in entries(docs)? {
        let name = file_name(&path);
        if !(name.starts_with(SOURCE_PREFIX) && path.extension().is_some_and(|extension| extension == "md")) {
            continue;
        }
        sources += 1;
        let text = read(&path)?;
        includes_tables |= name == RESULTS_PAGE && text.lines().any(|line| line == include);
        let mut lines = text.lines().enumerate().peekable();
        while let Some((index, line)) = lines.next() {
            let next = lines.peek().map_or("", |&(_, next)| next);
            for number in typed_results(line, next) {
                problems.push(format!("{name}, line {}: '{number}' is typed by hand", index + 1));
            }
        }
    }
    if !includes_tables {
        problems.push(format!("{RESULTS_PAGE} has no line '{include}'"));
    }
    reject(docs, problems)?;
    Ok(sources)
}

/// The tables with the numbers of a publication, or a sentence that there is none.
#[must_use]
pub fn render(publication: Option<&Publication>) -> String {
    publication.map_or_else(
        || {
            "No benchmark results are published yet. This section is generated from result files, and none is \
             in the repository.\n"
                .to_string()
        },
        Publication::render,
    )
}

impl Publication {
    /// Read the result files of a directory, or `None` if there are none in it.
    ///
    /// # Errors
    /// If the directory does not exist, or has anything other than a README and a valid file for each app.
    /// The files must be from the same workflow run, compare only Spikard apps and have a noise floor, and
    /// their medians and ratios must follow from their samples.
    pub fn read(directory: &Path) -> Result<Option<Self>, Error> {
        let mut files = BTreeMap::new();
        let mut problems = Vec::new();
        for path in entries(directory)? {
            let name = file_name(&path);
            if name == README {
                continue;
            }
            let Some(language) = Language::ALL
                .into_iter()
                .find(|language| name == format!("{language}.json"))
            else {
                problems.push(format!("'{name}' is not the result file of an app"));
                continue;
            };
            let file = ResultFile::parse(&read(&path)?).map_err(|source| Error::ResultFile {
                path,
                source: Box::new(source),
            })?;
            files.insert(language, file);
        }
        if !files.is_empty() {
            problems.extend(unfit(&files)?);
        }
        reject(directory, problems)?;
        Ok((!files.is_empty()).then_some(Self { files }))
    }

    fn render(&self) -> String {
        let mut text = self.introduction();
        for (category, heading, explanation) in [
            (
                Category::Raw,
                "Raw",
                "The server does not check the input of these routes.",
            ),
            (
                Category::Validated,
                "Validated",
                "The server checks the input of these routes before it calls the handler.",
            ),
        ] {
            let ratios = self.table(
                category,
                &Language::ALL[1..],
                &["Requests/s", "p50", "p90", "p99", "p99.9"],
                ratio_cells,
            );
            let measurements = self.table(
                category,
                &Language::ALL,
                &[
                    "Valid runs",
                    "Requests/s",
                    "p50 (µs)",
                    "p99 (µs)",
                    "CPU seconds per 1000 requests",
                    "Peak memory (MiB)",
                ],
                measured_cells,
            );
            if let Some((ratios, measurements)) = ratios.zip(measurements) {
                // Writing to a string does not fail.
                let _ = write!(
                    text,
                    "\n### {heading}\n\n{explanation}\n\n\
                     #### {heading}: compared with Rust\n\n{ratios}\n{caption}\n\
                     #### {heading}: measured values\n\n{measurements}\n{caption}",
                    caption = self.caption()
                );
            }
        }
        text
    }

    fn introduction(&self) -> String {
        let mut text = format!(
            "The tables compare the Python, TypeScript and Ruby apps with the Rust app from the same run. A ratio is \
             the median of an app divided by that of the Rust app. For requests/s a higher ratio is better, for a \
             latency percentile a lower one. The measured values are the median and, in parentheses, the lowest and \
             highest valid run. `{NO_RESULT}` means that too few runs were valid. The complete result files are in \
             [`{RESULTS}`]({REPOSITORY}/tree/main/{RESULTS}).\n"
        );
        if let Some(floor) = self.files.values().find_map(|file| file.noise_floor.as_ref()) {
            let percent = |value: f64| format!("{:.1} %", value * 100.0);
            let _ = write!(
                text,
                "\nA difference that is not larger than the noise floor is a tie. On this host the noise floor is {} for \
                 requests/s, and {}, {}, {} and {} for p50, p90, p99 and p99.9. It is the largest difference in {} pairs \
                 of results of unchanged apps.\n",
                percent(floor.requests_per_second),
                percent(floor.latency_us.p50),
                percent(floor.latency_us.p90),
                percent(floor.latency_us.p99),
                percent(floor.latency_us.p99_9),
                floor.pairs
            );
        }
        text
    }

    /// A row for each load and language, or `None` if no workload is of this category.
    fn table(
        &self,
        category: Category,
        languages: &[Language],
        columns: &[&str],
        cells: impl Fn(&WorkloadResult) -> Option<Vec<String>>,
    ) -> Option<String> {
        let mut rows = String::new();
        let baseline = &self.files.get(&Language::Rust)?.results;
        // `unfit` checked that the files have the same loads in the same order, and that all have a description.
        for index in (0..baseline.len()).filter(|index| baseline[*index].category == category) {
            for language in languages {
                let result = self.files.get(language)?.results.get(index)?;
                let load = load(result.load)?;
                let cells = cells(result).unwrap_or_else(|| vec![NO_RESULT.to_string(); columns.len()]);
                let _ = writeln!(
                    rows,
                    "| {} | {} | {} | {} |",
                    escape(&result.workload),
                    load,
                    display_name(*language),
                    cells.join(" | ")
                );
            }
        }
        (!rows.is_empty()).then(|| {
            format!(
                "| Workload | Load | App | {} |\n|{}\n{rows}",
                columns.join(" | "),
                " --- |".repeat(columns.len() + 3)
            )
        })
    }

    /// Where the numbers of a table come from.
    fn caption(&self) -> String {
        let Some(ResultFile { run, host, results, .. }) = self.files.get(&Language::Rust) else {
            return String::new();
        };
        let versions: Vec<String> = self
            .files
            .iter()
            .filter_map(|(language, file)| {
                let tools: Vec<String> = file
                    .results
                    .first()?
                    .app
                    .tool_versions
                    .iter()
                    .map(|(tool, version)| format!("{} {}", escape(tool), escape(version)))
                    .collect();
                Some(format!("{}: {}", display_name(*language), tools.join(", ")))
            })
            .collect();
        format!(
            "- Host: {}, {} logical cores, {:.1} GiB of memory, Linux {}\n\
             - Versions: {}\n\
             - Server processes for each app: {}\n\
             - Date: {}\n\
             - Commit: [`{}`]({REPOSITORY}/commit/{})\n\
             - Run: [{}]({})\n",
            escape(&host.cpu_model),
            host.logical_cores,
            crate::statistics::to_f64(host.memory_bytes) / BYTES_PER_GIB,
            escape(&host.kernel),
            versions.join("; "),
            results.first().map_or(0, |result| result.app.workers),
            date(run.started_at),
            &run.spikard_sha[..SHORT_SHA],
            run.spikard_sha,
            escape(&run.id),
            run.url.as_deref().unwrap_or_default(),
        )
    }
}

/// Why valid result files must not be published together.
fn unfit(files: &BTreeMap<Language, ResultFile>) -> Result<Vec<String>, Error> {
    let mut problems: Vec<String> = Language::ALL
        .into_iter()
        .filter(|language| !files.contains_key(language))
        .map(|language| format!("{language}.json is missing"))
        .collect();
    let Some(baseline) = files.get(&Language::Rust) else {
        return Ok(problems);
    };
    if !baseline.run.url.as_deref().is_some_and(is_workflow_run) {
        problems.push(format!("the run has no link to a workflow run of {REPOSITORY}"));
    }
    if baseline.noise_floor.is_none() {
        problems.push("the noise floor of the host was not measured, so no difference is a finding".to_string());
    }
    for (language, file) in files {
        if (&file.run, &file.host, &file.noise_floor) != (&baseline.run, &baseline.host, &baseline.noise_floor) {
            problems.push(format!("{language}.json is from another run than rust.json"));
        }
        if !file.not_supported.is_empty() {
            problems.push(format!("{language}.json has workloads that were not run"));
        }
        if !loads(file).eq(loads(baseline)) {
            problems.push(format!("{language}.json has other loads than rust.json"));
            continue;
        }
        for (result, baseline) in file.results.iter().zip(&baseline.results) {
            let app = &result.app;
            let mut problem = |text: &str| problems.push(format!("{language}.json, {}: {text}", result.workload));
            if load(result.load).is_none() {
                problem("the page has no table for stream workloads");
            }
            if app.framework != FRAMEWORK {
                problem("a comparison with another framework is not published here");
            }
            if app.language != language.name() {
                problem("the result is of an app in another language");
            }
            if app.workers != baseline.app.workers {
                problem("the app has another number of server processes than the Rust app");
            }
            if file
                .results
                .first()
                .is_some_and(|first| first.app.tool_versions != app.tool_versions)
            {
                problem("the versions differ from those of the first result");
            }
            if !follows_from_samples(*language, result, baseline, file)? {
                problem("the summary or a ratio does not follow from the samples");
            }
        }
    }
    Ok(problems)
}

fn loads(file: &ResultFile) -> impl Iterator<Item = (&str, Category, Load)> {
    file.results
        .iter()
        .map(|result| (result.workload.as_str(), result.category, result.load))
}

fn is_workflow_run(url: &str) -> bool {
    url.strip_prefix(REPOSITORY)
        .and_then(|path| path.strip_prefix("/actions/runs/"))
        .is_some_and(|id| !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Compute a result again, so that an edited median or verdict is not published.
fn follows_from_samples(
    language: Language,
    result: &WorkloadResult,
    baseline: &WorkloadResult,
    file: &ResultFile,
) -> Result<bool, Error> {
    let mut computed = WorkloadResult::new(
        result.workload.clone(),
        result.category,
        result.app.clone(),
        result.load,
        result.samples.clone(),
    );
    if language != Language::Rust {
        computed.compare_with(baseline, file.noise_floor.as_ref());
    }
    Ok(agree(&serde_json::to_value(computed)?, &serde_json::to_value(result)?))
}

fn agree(first: &Value, second: &Value) -> bool {
    match (first, second) {
        (Value::Number(first), Value::Number(second)) => first
            .as_f64()
            .zip(second.as_f64())
            .is_some_and(|(first, second)| (first - second).abs() <= TOLERANCE * first.abs().max(second.abs())),
        (Value::Object(first), Value::Object(second)) => {
            first.len() == second.len()
                && first
                    .iter()
                    .all(|(name, value)| second.get(name).is_some_and(|other| agree(value, other)))
        }
        _ => first == second,
    }
}

fn ratio_cells(result: &WorkloadResult) -> Option<Vec<String>> {
    let overhead = result.overhead.as_ref()?;
    let latency = overhead.latency_us;
    let cells = [
        overhead.requests_per_second,
        latency.p50,
        latency.p90,
        latency.p99,
        latency.p99_9,
    ];
    Some(cells.map(ratio_cell).to_vec())
}

fn ratio_cell(ratio: Ratio) -> String {
    match ratio.verdict {
        Some(Verdict::Higher | Verdict::Lower) => format!("{:.2}", ratio.ratio),
        Some(Verdict::Tie) => "tie".to_string(),
        // `unfit` refuses results without a noise floor, which are the ones without a verdict.
        None => "?".to_string(),
    }
}

fn measured_cells(result: &WorkloadResult) -> Option<Vec<String>> {
    let summary = result.summary.as_ref()?;
    let latency = summary.latency_us;
    Some(vec![
        format!("{} of {}", summary.runs, result.samples.len()),
        spread_cell(summary.requests_per_second, 1.0, 0),
        spread_cell(latency.p50, 1.0, 0),
        spread_cell(latency.p99, 1.0, 0),
        spread_cell(summary.cpu_seconds_per_1000_requests, 1.0, 3),
        spread_cell(summary.peak_memory_bytes, BYTES_PER_MIB, 1),
    ])
}

fn spread_cell(spread: Spread, unit: f64, decimals: usize) -> String {
    let [median, min, max] =
        [spread.median, spread.min, spread.max].map(|value| format!("{:.decimals$}", value / unit));
    format!("{median} ({min} to {max})")
}

/// Describe a load of HTTP requests, or `None` for a stream workload, whose metrics have no table.
fn load(load: Load) -> Option<String> {
    match load {
        Load::ClosedLoop { concurrency } => Some(format!("closed loop, {concurrency} connections")),
        Load::FixedRate { concurrency, rate } => {
            Some(format!("fixed rate of {rate} requests/s, {concurrency} connections"))
        }
        Load::EventStreams { .. } | Load::Calls { .. } => None,
    }
}

const fn display_name(language: Language) -> &'static str {
    match language {
        Language::Rust => "Rust",
        Language::Python => "Python",
        Language::TypeScript => "TypeScript",
        Language::Ruby => "Ruby",
    }
}

/// Text from a result file as Markdown, without a character that could mean something else there.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        if character.is_alphanumeric() || matches!(character, ' ' | '.' | ',' | '-') {
            escaped.push(character);
        } else if character.is_whitespace() || character.is_control() {
            escaped.push(' ');
        } else {
            let _ = write!(escaped, "&#{};", u32::from(character));
        }
    }
    escaped
}

/// The day of a Unix time in UTC, in the proleptic Gregorian calendar (Howard Hinnant's `civil_from_days`).
fn date(seconds: u64) -> String {
    let days = seconds / SECONDS_PER_DAY + 719_468;
    let day_of_era = days % 146_097;
    let year_of_era = (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Counted from March, so that the leap day is the last of a year.
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = days / 146_097 * 400 + year_of_era + u64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// The numbers in a line that look like results: those with a unit, such as `12.5 ms`, and all in a table, where
/// the unit is in the header. The unit may be on the `next` line.
fn typed_results(line: &str, next: &str) -> Vec<String> {
    let is_table = line.contains('|');
    let is_list_item = ["- ", "* ", "+ "]
        .iter()
        .any(|marker| next.trim_start().starts_with(marker));
    let text = format!("{line}\n{}", if is_list_item { "" } else { next });
    let mut found = Vec::new();
    let mut position = 0;
    while position < line.len() {
        let rest = &text[position..];
        let length = number_length(rest);
        if length == 0 {
            // A digit in a word, such as `p99.9`, is not a number.
            let word = run_length(rest, char::is_alphanumeric, &['.', '_']);
            position += word.max(rest.chars().next().map_or(1, char::len_utf8));
            continue;
        }
        let (number, after) = rest.split_at(length);
        match unit(after) {
            Some(unit) => found.push(format!("{number} {unit}")),
            None if is_table => found.push(number.to_string()),
            None => {}
        }
        position += length;
    }
    found
}

/// The length of the number a text begins with, or 0. Its digits may be in groups: `12,345` or `12 345`.
fn number_length(text: &str) -> usize {
    let is_digit = |character: char| character.is_ascii_digit();
    let mut length = run_length(text, is_digit, &['.', ',', '_', '\'']);
    while length > 0 {
        let rest = &text[length..];
        let group = rest.trim_start_matches(|character: char| character.is_whitespace() && character != '\n');
        if group.len() == rest.len() || run_length(group, is_digit, &[]) != 3 {
            break;
        }
        length = text.len() - group.len() + run_length(group, is_digit, &['.']);
    }
    length
}

/// The unit at the start of a text, with a `k` or `m` before it, as in `12k req/s`.
fn unit(text: &str) -> Option<String> {
    fn skip_gap(text: &str) -> &str {
        text.trim_start_matches(|character: char| {
            character.is_whitespace() || matches!(character, '*' | '_' | '`' | '~' | '-')
        })
    }
    let named = |text: &str| {
        UNITS.into_iter().find(|unit| {
            text.strip_prefix(unit)
                .is_some_and(|next| !next.starts_with(char::is_alphanumeric))
        })
    };
    let text = text.to_lowercase().replace("&nbsp;", " ");
    let text = skip_gap(&text);
    named(text).map(str::to_string).or_else(|| {
        ["k", "m"].into_iter().find_map(|scale| {
            let unit = named(skip_gap(text.strip_prefix(scale)?))?;
            Some(format!("{scale} {unit}"))
        })
    })
}

/// The length of the `allowed` characters at the start of a text, with single `joiners` between them.
fn run_length(text: &str, allowed: fn(char) -> bool, joiners: &[char]) -> usize {
    let mut length = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        let joins =
            index > 0 && joiners.contains(&character) && characters.peek().is_some_and(|(_, next)| allowed(*next));
        if !(allowed(character) || joins) {
            break;
        }
        length = index + character.len_utf8();
    }
    length
}

fn entries(directory: &Path) -> Result<Vec<PathBuf>, Error> {
    let mut paths = fs::read_dir(directory)
        .and_then(|entries| {
            entries
                .map(|entry| entry.map(|entry| entry.path()))
                .collect::<Result<Vec<_>, _>>()
        })
        .map_err(|source| Error::File {
            path: directory.to_path_buf(),
            source,
        })?;
    paths.sort();
    Ok(paths)
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map_or_default(|name| name.to_string_lossy().into_owned())
}

fn read(path: &Path) -> Result<String, Error> {
    fs::read_to_string(path).map_err(|source| Error::File {
        path: path.to_path_buf(),
        source,
    })
}

fn reject(document: &Path, problems: Vec<String>) -> Result<(), Error> {
    if problems.is_empty() {
        Ok(())
    } else {
        Err(Error::InvalidDocument {
            document: document.display().to_string(),
            problems,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_format_days_of_the_calendar() {
        for (seconds, expected) in [
            (0, "1970-01-01"),
            (951_782_400, "2000-02-29"),
            (1_798_156_799, "2026-12-24"),
            (1_798_156_800, "2026-12-25"),
            (4_107_542_400, "2100-03-01"),
        ] {
            assert_eq!(date(seconds), expected);
        }
    }

    #[test]
    fn should_find_numbers_with_a_unit() {
        for (line, expected) in [
            ("Python answers 12,345 req/s.", vec!["12,345 req/s"]),
            ("p99 is 1.5ms, or 2 MS", vec!["1.5 ms", "2 ms"]),
            ("| 20% | 3x |", vec!["20 %", "3 x"]),
            ("about 40\u{a0}µs", vec!["40 µs"]),
            ("1000 requests per second", vec!["1000 requests per second"]),
        ] {
            assert_eq!(typed_results(line, ""), expected, "{line}");
        }
    }

    #[test]
    fn should_find_numbers_in_other_spellings() {
        for (line, expected) in [
            ("It serves 12k req/s", "12 k req/s"),
            ("or 1.2 M requests", "1.2 m requests"),
            ("or 81 000 requests", "81 000 requests"),
            ("or 81\u{202f}000.5\u{202f}ms", "81\u{202f}000.5 ms"),
            ("**1.5** ms", "1.5 ms"),
            ("_1.5_ **ms**", "1.5 ms"),
            ("`1.5`&nbsp;ms", "1.5 ms"),
            ("a 1.5-second pause", "1.5 second"),
        ] {
            assert_eq!(typed_results(line, ""), [expected], "{line}");
        }
    }

    #[test]
    fn should_find_a_number_with_its_unit_on_the_next_line() {
        assert_eq!(
            typed_results("It answers 12,345", "requests per second."),
            ["12,345 requests per second"]
        );
        for next in ["", "- Requests are sent", "Latency is 2 ms"] {
            assert!(typed_results("as ADR 0035", next).is_empty(), "{next}");
        }
    }

    #[test]
    fn should_find_every_number_in_a_table() {
        for (line, expected) in [
            ("| App | p50 (ms) | p99.9 (ms) |", vec![]),
            ("| --- | ---: | ---: |", vec![]),
            ("| Python | 1.5 | **20** |", vec!["1.5", "20"]),
            ("Python | 81 000 | 2 ms", vec!["81 000", "2 ms"]),
        ] {
            assert_eq!(typed_results(line, ""), expected, "{line}");
        }
    }

    #[test]
    fn should_allow_numbers_that_are_not_results() {
        for line in [
            "ADR 0035 describes it, see #375.",
            "The p50 ms column has the median, p99.9 the tail.",
            "Five valid runs, or 3 msgpack bodies.",
            "[ADR](adr/0035-restore-benchmarks.md)",
            "1. Requests are sent.",
            "HTTP/1.1, x86_64 and HS256",
        ] {
            assert!(typed_results(line, "").is_empty(), "{line}");
        }
    }

    #[test]
    fn should_escape_markdown_and_html() {
        assert_eq!(escape("a|b\n<c>_[d]"), "a&#124;b &#60;c&#62;&#95;&#91;d&#93;");
        assert_eq!(escape("rustc 1.99.1, x86-64"), "rustc 1.99.1, x86-64");
    }

    #[test]
    fn should_accept_only_links_to_workflow_runs() {
        assert!(is_workflow_run(&format!("{REPOSITORY}/actions/runs/123")));
        for url in ["", "/actions", "/actions/runs/", "/actions/runs/1)", "/pull/1"] {
            assert!(!is_workflow_run(&format!("{REPOSITORY}{url}")), "{url}");
        }
        assert!(!is_workflow_run("https://example.com/actions/runs/1"));
    }
}
