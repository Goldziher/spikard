//! `spikard.toml`: what `spikard generate` generates without arguments.
//!
//! Every key has the name of the command line flag that it stands for. The file is turned into the requests
//! of the subcommands, so a target gives the same files as the equivalent command.

use super::error::OperationError;
use super::generate::{
    GenerateAsyncapiHandlersRequest, GenerateGraphqlRequest, GenerateJsonrpcRequest, GenerateOpenapiRequest,
    GenerateOptions, GenerateProtobufRequest, GenerateSqlRequest, check_graphql_target, default_api_title,
    default_api_version, dto_config,
};
use super::options::{DecimalMode, DtoStyle, GraphqlTarget, Language, ProtobufTarget, SqlDialect};
use crate::workspace::{PROJECT_FILE, ProjectPath, Workspace};
use serde::Deserialize;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};
use toml::Spanned;

/// Configuration of a Spikard project, the content of `spikard.toml`. The directory of the file is the
/// project root: relative paths start there, and paths outside are refused.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
pub(super) struct ProjectConfig {
    /// What `spikard generate` generates
    #[serde(default)]
    generate: GenerateConfig,
}

/// Defaults and targets of `spikard generate`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct GenerateConfig {
    /// Language of every target that names none, and of a subcommand without `--lang`
    lang: Option<Language>,
    /// Directory of every target that names none, and of a subcommand without `--out` (default: `generated`)
    out: Option<ProjectPath>,
    /// Schemas for `spikard generate openapi`
    #[serde(default)]
    openapi: Vec<OpenapiTarget>,
    /// Schemas for `spikard generate asyncapi`
    #[serde(default)]
    asyncapi: Vec<AsyncapiTarget>,
    /// Schemas for `spikard generate jsonrpc`
    #[serde(default)]
    jsonrpc: Vec<JsonrpcTarget>,
    /// Schemas for `spikard generate graphql`
    #[serde(default)]
    graphql: Vec<GraphqlSchemaTarget>,
    /// Schemas for `spikard generate protobuf`
    #[serde(default)]
    protobuf: Vec<ProtobufSchemaTarget>,
    /// Queries for `spikard generate sql`
    #[serde(default)]
    sql: Vec<SqlTarget>,
}

/// An `OpenAPI` schema.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct OpenapiTarget {
    /// Path to the schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    schema: Spanned<ProjectPath>,
    /// Language to generate code for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
    /// How models are declared; each value belongs to one language
    #[cfg_attr(feature = "mcp", schemars(with = "Option<DtoStyle>"))]
    dto: Option<Spanned<DtoStyle>>,
    /// Fail if the schema has a construct that the code does not carry, instead of returning a warning
    #[serde(default)]
    strict: bool,
}

/// An `AsyncAPI` schema.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct AsyncapiTarget {
    /// Path to the schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    schema: Spanned<ProjectPath>,
    /// Language to generate code for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
    /// How models are declared; each value belongs to one language
    #[cfg_attr(feature = "mcp", schemars(with = "Option<DtoStyle>"))]
    dto: Option<Spanned<DtoStyle>>,
}

/// An `OpenRPC` schema.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct JsonrpcTarget {
    /// Path to the schema file (JSON or YAML)
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    schema: Spanned<ProjectPath>,
    /// Language to generate code for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
}

/// A GraphQL schema.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct GraphqlSchemaTarget {
    /// Path to the schema file (.graphql, .gql, or .json for introspection)
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    schema: Spanned<ProjectPath>,
    /// Language to generate code for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
    /// Part of the schema to generate code for (default: `all`)
    #[cfg_attr(feature = "mcp", schemars(with = "Option<GraphqlTarget>"))]
    target: Option<Spanned<GraphqlTarget>>,
}

/// A Protobuf schema.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct ProtobufSchemaTarget {
    /// Path to the .proto schema file
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    schema: Spanned<ProjectPath>,
    /// Language to generate code for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
    /// Part of the schema to generate code for (default: `all`)
    target: Option<ProtobufTarget>,
    /// Directories used to resolve imported .proto files
    #[serde(default)]
    include: Vec<ProjectPath>,
}

/// Annotated SQL queries.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[cfg_attr(
    feature = "mcp",
    derive(rmcp::schemars::JsonSchema),
    schemars(crate = "rmcp::schemars")
)]
struct SqlTarget {
    /// Directory or single file with annotated `.sql` queries
    #[cfg_attr(feature = "mcp", schemars(with = "ProjectPath"))]
    queries: Spanned<ProjectPath>,
    /// Paths to schema DDL, files or directories; at least one is required
    #[cfg_attr(feature = "mcp", schemars(with = "Vec<ProjectPath>", length(min = 1)))]
    schema: Spanned<Vec<ProjectPath>>,
    /// Language to write sidecar entries for (default: `generate.lang`)
    lang: Option<Language>,
    /// Directory to write to (default: `generate.out`)
    out: Option<ProjectPath>,
    /// SQL dialect of the schema and the queries (default: `postgresql`)
    dialect: Option<SqlDialect>,
    /// How decimals appear in JSON (default: `string-pattern`)
    decimal_mode: Option<DecimalMode>,
    /// Fail on unrecognised neutral types instead of falling back to any JSON
    #[serde(default)]
    strict: bool,
    /// Do not write the `OpenAPI` 3.1 spec
    #[serde(default)]
    no_openapi: bool,
    /// API title in the `OpenAPI` spec (default: `Generated API`)
    api_title: Option<String>,
    /// API version in the `OpenAPI` spec (default: `0.1.0`)
    api_version: Option<String>,
}

/// The request of one target.
pub(super) enum Target {
    Openapi(GenerateOpenapiRequest),
    Asyncapi(GenerateAsyncapiHandlersRequest),
    Jsonrpc(GenerateJsonrpcRequest),
    Graphql(GenerateGraphqlRequest),
    Protobuf(GenerateProtobufRequest),
    Sql(GenerateSqlRequest),
}

impl Target {
    /// The schema of the target; for SQL, the queries.
    pub(super) const fn schema(&self) -> &ProjectPath {
        match self {
            Self::Openapi(request) => &request.schema,
            Self::Asyncapi(request) => &request.schema,
            Self::Jsonrpc(request) => &request.schema,
            Self::Graphql(request) => &request.schema,
            Self::Protobuf(request) => &request.schema,
            Self::Sql(request) => &request.queries,
        }
    }
}

/// A `spikard.toml` whose keys and values are known, with its text, so that an error can name the line.
#[derive(Debug)]
pub(super) struct ProjectFile {
    path: PathBuf,
    text: String,
    config: ProjectConfig,
}

impl ProjectFile {
    /// Read the file in the project root, if there is one.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be read, or has a key or value that is not valid.
    pub(super) fn load(workspace: &Workspace) -> Result<Option<Self>, OperationError> {
        let path = workspace.confine(Path::new(PROJECT_FILE))?;
        match std::fs::read_to_string(&path) {
            Ok(text) => Self::parse(path, text).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(OperationError::InvalidProjectFile {
                path,
                position: None,
                reason: error.to_string(),
            }),
        }
    }

    fn parse(path: PathBuf, text: String) -> Result<Self, OperationError> {
        match toml::from_str(&text) {
            Ok(config) => Ok(Self { path, text, config }),
            Err(mut error) => {
                let position = error.span().map(|span| position(&text, span.start));
                // Without the text, the message names the key instead of quoting the line.
                error.set_input(None);
                let reason = error.to_string().lines().collect::<Vec<_>>().join(" ");
                Err(OperationError::InvalidProjectFile { path, position, reason })
            }
        }
    }

    /// Language of a request that names none.
    pub(super) const fn language(&self) -> Option<Language> {
        self.config.generate.lang
    }

    /// Directory of a request that names none.
    pub(super) const fn out(&self) -> Option<&ProjectPath> {
        self.config.generate.out.as_ref()
    }

    /// The request of every target.
    ///
    /// # Errors
    ///
    /// Returns an error if there is no target, if a target has no language, if a value does not fit the
    /// language or if an input does not exist.
    pub(super) fn targets(&self, workspace: &Workspace) -> Result<Vec<Target>, OperationError> {
        let config = &self.config.generate;
        let mut targets = Vec::new();
        for target in &config.openapi {
            self.check_input(workspace, "openapi.schema", &target.schema)?;
            let options = self.options("openapi", target.lang, target.out.as_ref(), &target.schema.span())?;
            targets.push(Target::Openapi(GenerateOpenapiRequest {
                schema: target.schema.get_ref().clone(),
                dto: self.dto("openapi", options.language, target.dto.as_ref())?,
                strict: target.strict,
                stdout: false,
                options,
            }));
        }
        for target in &config.asyncapi {
            self.check_input(workspace, "asyncapi.schema", &target.schema)?;
            let options = self.options("asyncapi", target.lang, target.out.as_ref(), &target.schema.span())?;
            targets.push(Target::Asyncapi(GenerateAsyncapiHandlersRequest {
                schema: target.schema.get_ref().clone(),
                dto: self.dto("asyncapi", options.language, target.dto.as_ref())?,
                stdout: false,
                options,
            }));
        }
        for target in &config.jsonrpc {
            self.check_input(workspace, "jsonrpc.schema", &target.schema)?;
            targets.push(Target::Jsonrpc(GenerateJsonrpcRequest {
                schema: target.schema.get_ref().clone(),
                stdout: false,
                options: self.options("jsonrpc", target.lang, target.out.as_ref(), &target.schema.span())?,
            }));
        }
        for target in &config.graphql {
            targets.push(Target::Graphql(self.graphql_request(workspace, target)?));
        }
        for target in &config.protobuf {
            self.check_input(workspace, "protobuf.schema", &target.schema)?;
            targets.push(Target::Protobuf(GenerateProtobufRequest {
                schema: target.schema.get_ref().clone(),
                target: target.target.unwrap_or_default(),
                include: target.include.clone(),
                stdout: false,
                options: self.options("protobuf", target.lang, target.out.as_ref(), &target.schema.span())?,
            }));
        }
        for target in &config.sql {
            targets.push(Target::Sql(self.sql_request(workspace, target)?));
        }
        if targets.is_empty() {
            return Err(self.invalid(
                None,
                "it lists nothing to generate; add a table such as `[[generate.openapi]]` with a `schema`".to_string(),
            ));
        }
        Ok(targets)
    }

    /// The DTO style of a target, or an error at its place if it does not belong to `language`.
    fn dto(
        &self,
        table: &str,
        language: Option<Language>,
        dto: Option<&Spanned<DtoStyle>>,
    ) -> Result<Option<DtoStyle>, OperationError> {
        if let (Some(language), Some(dto)) = (language, dto) {
            dto_config(language, Some(*dto.get_ref()))
                .map_err(|error| self.invalid_key(&format!("{table}.dto"), &dto.span(), &error.to_string()))?;
        }
        Ok(dto.map(|dto| *dto.get_ref()))
    }

    fn graphql_request(
        &self,
        workspace: &Workspace,
        target: &GraphqlSchemaTarget,
    ) -> Result<GenerateGraphqlRequest, OperationError> {
        self.check_input(workspace, "graphql.schema", &target.schema)?;
        let options = self.options("graphql", target.lang, target.out.as_ref(), &target.schema.span())?;
        if let (Some(language), Some(part)) = (options.language, &target.target) {
            check_graphql_target(language, *part.get_ref())
                .map_err(|error| self.invalid_key("graphql.target", &part.span(), &error.to_string()))?;
        }
        Ok(GenerateGraphqlRequest {
            schema: target.schema.get_ref().clone(),
            target: target.target.as_ref().map(|part| *part.get_ref()).unwrap_or_default(),
            stdout: false,
            options,
        })
    }

    fn sql_request(&self, workspace: &Workspace, target: &SqlTarget) -> Result<GenerateSqlRequest, OperationError> {
        self.check_input(workspace, "sql.queries", &target.queries)?;
        let span = target.schema.span();
        if target.schema.get_ref().is_empty() {
            return Err(self.invalid_key("sql.schema", &span, "at least one path is required"));
        }
        for path in target.schema.get_ref() {
            self.check_exists(workspace, "sql.schema", path, &span)?;
        }
        Ok(GenerateSqlRequest {
            queries: target.queries.get_ref().clone(),
            schema: target.schema.get_ref().clone(),
            dialect: target.dialect.unwrap_or_default(),
            decimal_mode: target.decimal_mode.unwrap_or_default(),
            strict: target.strict,
            no_openapi: target.no_openapi,
            api_title: target.api_title.clone().unwrap_or_else(default_api_title),
            api_version: target.api_version.clone().unwrap_or_else(default_api_version),
            options: self.options("sql", target.lang, target.out.as_ref(), &target.queries.span())?,
        })
    }

    /// Options of a target, or an error at `span` if neither the target nor the file names a language.
    fn options(
        &self,
        table: &str,
        lang: Option<Language>,
        out: Option<&ProjectPath>,
        span: &Range<usize>,
    ) -> Result<GenerateOptions, OperationError> {
        let language = lang.or(self.config.generate.lang).ok_or_else(|| {
            let reason = "no language; set it here or as `generate.lang` for every target";
            self.invalid_key(&format!("{table}.lang"), span, reason)
        })?;
        Ok(GenerateOptions {
            language: Some(language),
            out: out.or_else(|| self.out()).cloned(),
            ..GenerateOptions::default()
        })
    }

    fn check_input(&self, workspace: &Workspace, key: &str, path: &Spanned<ProjectPath>) -> Result<(), OperationError> {
        self.check_exists(workspace, key, path.get_ref(), &path.span())
    }

    fn check_exists(
        &self,
        workspace: &Workspace,
        key: &str,
        path: &ProjectPath,
        span: &Range<usize>,
    ) -> Result<(), OperationError> {
        if workspace.resolve(path)?.exists() {
            Ok(())
        } else {
            Err(self.invalid_key(key, span, &format!("'{path}' does not exist")))
        }
    }

    /// An error in the value at `span`. `key` starts below `generate`.
    fn invalid_key(&self, key: &str, span: &Range<usize>, reason: &str) -> OperationError {
        self.invalid(
            Some(position(&self.text, span.start)),
            format!("`generate.{key}`: {reason}"),
        )
    }

    fn invalid(&self, position: Option<(u64, u64)>, reason: String) -> OperationError {
        OperationError::InvalidProjectFile {
            path: self.path.clone(),
            position,
            reason,
        }
    }
}

/// Line and column of a byte offset, both starting at 1.
fn position(text: &str, offset: usize) -> (u64, u64) {
    let before = text.get(..offset).unwrap_or(text);
    let line_start = before.rfind('\n').map_or(0, |index| index + 1);
    let count = |number: usize| u64::try_from(number + 1).unwrap_or(u64::MAX);
    (
        count(before.matches('\n').count()),
        count(before[line_start..].chars().count()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::operations::ErrorCode;
    use tempfile::{TempDir, tempdir};

    fn project(text: &str) -> (TempDir, Workspace) {
        let directory = tempdir().expect("temp dir");
        std::fs::write(directory.path().join(PROJECT_FILE), text).expect("write project file");
        std::fs::write(directory.path().join("api.yaml"), "").expect("write schema");
        let workspace = Workspace::at(directory.path()).expect("root");
        (directory, workspace)
    }

    fn targets(text: &str) -> Result<Vec<Target>, OperationError> {
        let (_directory, workspace) = project(text);
        ProjectFile::load(&workspace)?
            .expect("the file exists")
            .targets(&workspace)
    }

    #[test]
    fn a_target_takes_what_it_does_not_name_from_the_defaults() {
        let text = "[generate]\nlang = \"python\"\nout = \"code\"\n\n\
                    [[generate.openapi]]\nschema = \"api.yaml\"\n\n\
                    [[generate.openapi]]\nschema = \"api.yaml\"\nlang = \"ruby\"\nout = \"lib\"\n";
        let targets = targets(text).expect("targets");
        let options: Vec<(Option<Language>, Option<ProjectPath>)> = targets
            .into_iter()
            .map(|target| match target {
                Target::Openapi(request) => (request.options.language, request.options.out),
                _ => panic!("only OpenAPI targets are listed"),
            })
            .collect();
        assert_eq!(
            options,
            [
                (Some(Language::Python), Some("code".into())),
                (Some(Language::Ruby), Some("lib".into())),
            ]
        );
    }

    #[test]
    fn an_error_names_the_key_and_the_line() {
        let openapi = "[generate]\nlang = \"python\"\n[[generate.openapi]]\n";
        let cases = [
            ("[codegen]\n".to_string(), "codegen", 1),
            ("[generate]\nlanguage = \"python\"\n".to_string(), "language", 2),
            ("[generate]\n\nlang = \"cobol\"\n".to_string(), "generate.lang", 3),
            (
                format!("{openapi}schema = \"api.yaml\"\noutput = \"api.py\"\n"),
                "output",
                5,
            ),
            (
                format!("{openapi}schema = \"api.yaml\"\nout = 1\n"),
                "generate.openapi.out",
                5,
            ),
            (
                format!("{openapi}schema = \"api.yaml\"\ndto = \"zod\"\n"),
                "generate.openapi.dto",
                5,
            ),
            (
                format!("{openapi}schema = \"missing.yaml\"\n"),
                "generate.openapi.schema",
                4,
            ),
            (format!("{openapi}out = \"code\"\n"), "schema", 3),
            (
                "[[generate.jsonrpc]]\nschema = \"api.yaml\"\n".to_string(),
                "generate.jsonrpc.lang",
                2,
            ),
            (
                "[[generate.graphql]]\nschema = \"api.yaml\"\nlang = \"php\"\ntarget = \"rbs\"\n".to_string(),
                "generate.graphql.target",
                4,
            ),
            (
                "[[generate.sql]]\nqueries = \"api.yaml\"\nschema = []\nlang = \"php\"\n".to_string(),
                "generate.sql.schema",
                3,
            ),
        ];
        for (text, key, line) in cases {
            let error = targets(&text).err().unwrap_or_else(|| panic!("not valid: {text}"));
            let report = error.report();
            assert_eq!(report.code, ErrorCode::InvalidInput, "{text}");
            assert!(report.message.contains(key), "{text}: {}", report.message);
            let location = report.location.expect("a location");
            assert_eq!(location.line, Some(line), "{text}: {}", report.message);
        }
    }

    #[test]
    fn a_file_without_targets_is_reported() {
        for text in ["", "[generate]\nlang = \"python\"\n"] {
            let error = targets(text).err().expect("nothing to generate");
            assert_eq!(error.code(), ErrorCode::InvalidInput);
            assert!(error.to_string().contains("[[generate.openapi]]"), "{error}");
        }
    }

    #[test]
    fn a_missing_file_is_no_error_and_a_path_outside_the_root_is() {
        let directory = tempdir().expect("temp dir");
        let workspace = Workspace::at(directory.path()).expect("root");
        assert!(ProjectFile::load(&workspace).expect("no file").is_none());

        let error = targets("[generate]\nlang = \"python\"\n[[generate.openapi]]\nschema = \"../api.yaml\"\n")
            .err()
            .expect("outside the root");
        assert_eq!(error.code(), ErrorCode::PathOutsideRoot);
    }

    #[test]
    fn positions_count_lines_and_characters_from_one() {
        let text = "a\n\u{e4}b\n";
        assert_eq!(position(text, 0), (1, 1));
        assert_eq!(position(text, 2), (2, 1));
        assert_eq!(position(text, 4), (2, 2));
        assert_eq!(position(text, 1000), (3, 1));
    }
}
