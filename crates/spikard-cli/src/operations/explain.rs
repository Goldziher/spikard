//! Explanation of the error codes: the table behind `spikard explain` and the MCP tool `explain_error`.

use super::error::{ErrorCode, ExitStatus};
use clap::Args;
use serde::{Deserialize, Serialize};

/// Explain an error code.
#[derive(Debug, Clone, Args, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ExplainErrorRequest {
    /// The `code` of an error report
    #[arg(value_enum)]
    pub code: ErrorCode,
}

/// What an error code means and what to do about it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub struct ErrorExplanation {
    /// The explained code
    pub code: ErrorCode,
    /// Exit code of the CLI for a failure of this kind
    pub exit_code: u8,
    /// What the code means
    pub meaning: String,
    /// When it occurs, and what the failed call left behind
    pub explanation: String,
    /// Suggested fixes; the `hint` of the error report says which one applies, if it is not null
    pub fixes: Vec<String>,
}

/// Look up `code` in the table of error codes, which is part of the binary.
#[must_use]
pub fn explain_error(request: &ExplainErrorRequest) -> ErrorExplanation {
    let code = request.code;
    let (explanation, fixes) = entry(code);
    ErrorExplanation {
        code,
        exit_code: ExitStatus::from(code).code(),
        meaning: code.meaning().to_string(),
        explanation: explanation.to_string(),
        fixes: fixes.iter().map(ToString::to_string).collect(),
    }
}

/// Explanation and fixes. The match has no wildcard, so a new code does not compile without an entry.
const fn entry(code: ErrorCode) -> (&'static str, &'static [&'static str]) {
    match code {
        ErrorCode::UsageError => (
            "The request is wrong, not the schema: a missing or unknown argument, a value that the language does not \
             support, options that exclude each other, or two outputs with one path. No file was written. An MCP client gets this code as a JSON-RPC `invalid_params` error, with the report in its data.",
            &[
                "Read the message: it names the argument.",
                "Compare the arguments with `spikard <command> --help`, or with the input schema in `tools/list`.",
                "If no language was found, pass `--lang` (`language` in MCP) or set `lang` below `[generate]` in \
                 spikard.toml.",
            ],
        ),
        ErrorCode::PathOutsideRoot => (
            "Every path is resolved below one project root, and symbolic links are followed. The path, or an import \
             of the schema, ends outside this root. No file was written.",
            &[
                "Use a path below the project root. The message names the root.",
                "Move the schema and the files it imports into the project.",
                "Start spikard with `--root <directory>` for a directory that holds both the schema and the output.",
            ],
        ),
        ErrorCode::PathUnresolvable => (
            "The path cannot be followed to its end, so nothing says whether it stays in the project root. The usual \
             causes are a dangling symbolic link, a loop of links and a directory without read permission. No file \
             was written.",
            &[
                "Remove or correct the symbolic link in the path.",
                "Check the permissions of the directories in the path.",
            ],
        ),
        ErrorCode::NoProjectRoot => (
            "Spikard needs a directory that all paths stay in. The MCP server does not fall back to its working \
             directory, because that belongs to whatever started it. The code also stands for a root that is not a \
             readable directory.",
            &[
                "Pass `--root <directory>`, for example in the arguments of the server in the MCP configuration.",
                "Create a spikard.toml in the root of the project. An empty file is enough.",
                "Use a client that names its MCP roots.",
            ],
        ),
        ErrorCode::InputNotFound => (
            "A schema, a directory with imports or a file with tables does not exist at the resolved path. Relative \
             paths start at the project root, not at the working directory. No file was written.",
            &[
                "Correct the path. The location of the report is the path that was tried.",
                "Give the path relative to the project root, which the hint names.",
            ],
        ),
        ErrorCode::InvalidInput => (
            "A schema or spikard.toml was read, and it is not valid or uses something that no code can be generated \
             from. No file was written. The causes run from the generator to the parser. The location has a line \
             and a column, or a JSON Pointer to the value.",
            &[
                "Correct the file at the location of the report. The last cause is the most specific one.",
                "Run `spikard validate <kind> <spec>` (`validate` in MCP) to get the diagnostics without generating.",
                "Check that the command fits the kind of the schema, for example `generate jsonrpc` for OpenRPC.",
            ],
        ),
        ErrorCode::StaleOutput => (
            "`--check` compared the output with the schema and found files that are missing or that a run would \
             change. Files that are yours to edit count only if they are missing. No file was written.",
            &[
                "Run the same command without `--check` (`check` in MCP) and commit the result.",
                "Show the changes with `--diff` (`diff` in MCP).",
                "Do not edit a generated file. Change the schema, or the files that later runs keep.",
            ],
        ),
        ErrorCode::WriteConflict => (
            "At least one output path holds a file that Spikard did not generate, so it may be yours. The run stopped \
             and every such file is as it was. Conflicts are found before the first write, unless another program \
             creates a file during the run.",
            &[
                "List the planned action of every file with `--dry-run` (`dry_run` in MCP).",
                "Write to another directory with `--out` (`out` in MCP).",
                "Move the files that are in the way, or pass `--force` (`force` in MCP) to lose their content.",
            ],
        ),
        ErrorCode::InternalError => (
            "The request and the input were accepted, and something else failed, such as a write to a full disk or to \
             a directory without write permission. `init` undoes its writes; a `generate` command may have written \
             some of its files. The code also covers defects of Spikard.",
            &[
                "Read the causes. If they name a file, check its permissions and the free space.",
                "Run the command again with `RUST_LOG=debug` to get the diagnostics on stderr.",
                "Report it with the command and the output at https://github.com/Goldziher/spikard/issues.",
            ],
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn every_code_has_an_entry_of_its_own() {
        let mut texts = BTreeSet::new();
        for code in ErrorCode::ALL {
            let explained = explain_error(&ExplainErrorRequest { code });
            assert_eq!(explained.code, code);
            assert_eq!(explained.exit_code, ExitStatus::from(code).code());
            assert_eq!(explained.meaning, code.meaning());
            assert!(!explained.fixes.is_empty(), "{code:?}");
            for text in explained.fixes.iter().chain([&explained.explanation]) {
                assert!(text.ends_with('.'), "{code:?}: {text}");
                assert!(!text.contains("  "), "{code:?}: {text}");
                assert!(texts.insert(text.clone()), "{code:?} repeats: {text}");
            }
        }
    }
}
