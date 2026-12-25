//! Errors that stop e2e generation.

use std::path::PathBuf;

use crate::capability::Capability;

/// Why the harnesses for a language could not be generated.
#[derive(Debug, thiserror::Error)]
pub enum HarnessError {
    /// A fixture file or directory could not be read.
    #[error("cannot read fixtures at {}: {source}", .path.display())]
    Read {
        /// File or directory that failed.
        path: PathBuf,
        /// Underlying I/O failure.
        source: std::io::Error,
    },

    /// A fixture file is not valid JSON, or uses a behaviour or feature outside the closed vocabulary.
    #[error("invalid fixture file {}: {source}", .path.display())]
    Parse {
        /// File that failed.
        path: PathBuf,
        /// Underlying parse failure.
        source: serde_json::Error,
    },

    /// An HTTP fixture does not say what its handler does.
    #[error("fixture `{fixture}` has an `http` block but no `behaviour`")]
    MissingBehaviour {
        /// Fixture identifier.
        fixture: String,
    },

    /// A fixture configures a middleware that does not exist.
    #[error("fixture `{fixture}` configures unknown middleware `{middleware}`")]
    UnknownMiddleware {
        /// Fixture identifier.
        fixture: String,
        /// Key in `handler.middleware`.
        middleware: String,
    },

    /// A fixture's middleware block has a setting that no harness would apply.
    #[error("fixture `{fixture}` has unknown setting `{setting}` in its `{middleware}` middleware")]
    UnknownMiddlewareSetting {
        /// Fixture identifier.
        fixture: String,
        /// Key in `handler.middleware`.
        middleware: &'static str,
        /// Key inside that block.
        setting: String,
    },

    /// A fixture's middleware block lacks the setting that turns it on.
    #[error("fixture `{fixture}` configures `{middleware}` middleware without `{setting}`")]
    MissingMiddlewareSetting {
        /// Fixture identifier.
        fixture: String,
        /// Key in `handler.middleware`.
        middleware: &'static str,
        /// Key the block needs.
        setting: &'static str,
    },

    /// A fixture echoes validated parameters but declares none.
    #[error("fixture `{fixture}` echoes validated parameters but its handler declares no `parameters`")]
    EchoWithoutParameters {
        /// Fixture identifier.
        fixture: String,
    },

    /// The binding cannot drive the fixture and nobody has recorded that.
    #[error(
        "the {language} binding has no API to drive `{capability}`, needed by fixture `{fixture}` in category \
         `{category}`; add the API, or record the gap in crates/spikard-e2e-http/binding-gaps.json"
    )]
    UndeclaredGap {
        /// Binding language.
        language: String,
        /// Fixture category.
        category: String,
        /// Capability that is missing.
        capability: Capability,
        /// First fixture that needs it.
        fixture: String,
    },

    /// The test of a fixture without a route would pass, because it expects what an unknown path answers.
    #[error(
        "fixture `{fixture}` has no route in the {language} harness and expects only a 404, which any unknown path \
         answers; make it expect something else"
    )]
    SatisfiedWithoutRoute {
        /// Binding language.
        language: String,
        /// Fixture identifier.
        fixture: String,
    },

    /// A recorded gap has been closed.
    #[error(
        "binding-gaps.json says the {language} binding cannot drive `{capability}`, but it can; remove the binding \
         from that entry"
    )]
    StaleGap {
        /// Binding language.
        language: String,
        /// Capability that is no longer missing.
        capability: Capability,
    },

    /// `binding-gaps.json` cannot be parsed.
    #[error("invalid binding-gaps.json: {0}")]
    InvalidGaps(#[source] serde_json::Error),

    /// The e2e language is neither harness-driven nor recorded as a contract suite.
    #[error("no harness for `{0}`: add one, or record it under `contract_suites` in binding-gaps.json")]
    UnknownLanguage(String),

    /// The mutation check does not know which registration makes a category's tests pass.
    #[error("the mutation check has no entry for category `{category}`; add it to `registrations` in mutation.rs")]
    MissingMutation {
        /// Fixture category.
        category: String,
    },

    /// A harness makes a registration that the mutation check cannot find in a route.
    #[error(
        "the {language} harness drives `{capability}`, which category `{category}` is about, but the mutation check \
         does not know where a route carries it; add it to `location` in mutation.rs"
    )]
    MissingLocation {
        /// Binding language.
        language: String,
        /// Fixture category.
        category: String,
        /// Capability without a location.
        capability: Capability,
    },

    /// Removing a category's registration leaves its routes as they were, and no recorded gap explains it.
    #[error(
        "no route of category `{category}` in the {language} harness has a registration to remove, and \
         binding-gaps.json does not say why; correct the entry in `registrations` in mutation.rs"
    )]
    NothingToRemove {
        /// Binding language.
        language: String,
        /// Fixture category.
        category: String,
    },

    /// A variant harness is the harness itself.
    #[error("the {0} variant does not differ from the generated harness")]
    UnchangedVariant(String),
}
