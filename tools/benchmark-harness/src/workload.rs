//! The workload file and the requests it describes.

mod generate;

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use generate::{ExpectedBody, ExpectedHeader, ExpectedResponse, PreparedRequest};

use crate::{Error, schema, template};

const DOCUMENT: &str = "the workload file";
const WORKLOADS: &str = include_str!("../../../testing_data/bench/workloads.json");
const SCHEMA: &str = include_str!("../../../testing_data/bench/schema.json");

/// The workload file: the routes an app serves and the workloads run against them.
#[derive(Debug, Clone, Deserialize)]
pub struct WorkloadSuite {
    pub routes: Vec<Route>,
    pub workloads: Vec<Workload>,
}

/// One endpoint of a benchmark app.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Route {
    pub id: String,
    pub method: String,
    pub path: String,
    pub handler: Handler,
    pub jwt_auth: Option<JwtAuth>,
    /// The remaining fields, which are those of spikard's `RouteMetadata`.
    #[serde(flatten)]
    pub metadata: BTreeMap<String, Value>,
}

/// The token check of a route.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JwtAuth {
    pub secret: String,
    pub algorithm: String,
}

/// What the handler of a route does.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Handler {
    pub wait_ms: Option<u64>,
    pub respond: Reply,
}

/// The template of a handler's response body.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reply {
    Text(String),
    Json(Value),
}

/// Whether a route checks its input. Results of the two are never in one table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Raw,
    Validated,
}

/// A stream of requests to one route and the response each must get.
#[derive(Debug, Clone, Deserialize)]
pub struct Workload {
    pub id: String,
    pub description: String,
    pub route: String,
    pub category: Category,
    /// The numbers of concurrent connections to run at.
    pub connections: Vec<u32>,
    #[serde(default)]
    variables: BTreeMap<String, Variable>,
    request: RequestTemplate,
    response: ResponseTemplate,
    #[serde(default)]
    checks: Vec<Check>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Variable {
    Items { min_bytes: usize },
    Bytes { length: usize },
    Jwt,
}

#[derive(Debug, Clone, Deserialize)]
struct RequestTemplate {
    target: String,
    #[serde(default)]
    headers: BTreeMap<String, String>,
    body: Option<BodyTemplate>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "snake_case")]
enum BodyTemplate {
    Json(Value),
    Form(BTreeMap<String, String>),
    Multipart {
        fields: BTreeMap<String, String>,
        file: FileTemplate,
    },
    Bytes(String),
}

#[derive(Debug, Clone, Deserialize)]
struct FileTemplate {
    name: String,
    filename: String,
    content_type: String,
    content: String,
}

#[derive(Debug, Clone, Deserialize)]
struct ResponseTemplate {
    status: u16,
    #[serde(default)]
    headers: BTreeMap<String, ExpectedHeader>,
    body: Option<ExpectedBody>,
}

#[derive(Debug, Clone, Deserialize)]
struct Check {
    name: String,
    request: RequestTemplate,
    response: ResponseTemplate,
}

/// A workload with its route.
#[derive(Debug, Clone, Copy)]
pub struct Case<'suite> {
    pub workload: &'suite Workload,
    pub route: &'suite Route,
}

impl Route {
    /// Whether the server checks the input before the handler: against a schema or a typed path.
    #[must_use]
    pub fn validates_input(&self) -> bool {
        self.metadata.contains_key("request_schema")
            || self.metadata.contains_key("parameter_schema")
            || self.path.contains(':')
    }
}

impl WorkloadSuite {
    /// The suite in `testing_data/bench/workloads.json`.
    ///
    /// # Errors
    /// If the file is invalid.
    pub fn bundled() -> Result<Self, Error> {
        Self::parse(WORKLOADS)
    }

    /// Read a workload file and check it against its schema and the rules a schema cannot express.
    ///
    /// # Errors
    /// If the text is not JSON or breaks a rule.
    pub fn parse(text: &str) -> Result<Self, Error> {
        let document: Value = serde_json::from_str(text)?;
        schema::validate(DOCUMENT, SCHEMA, &document)?;
        let suite: Self = serde_json::from_value(document)?;
        let problems = suite.problems()?;
        if problems.is_empty() {
            Ok(suite)
        } else {
            Err(Error::InvalidDocument {
                document: DOCUMENT.to_string(),
                problems,
            })
        }
    }

    /// Every workload with its route.
    pub fn cases(&self) -> impl Iterator<Item = Case<'_>> {
        self.workloads
            .iter()
            .filter_map(move |workload| self.route(&workload.route).map(|route| Case { workload, route }))
    }

    /// The workload with this id.
    #[must_use]
    pub fn case(&self, id: &str) -> Option<Case<'_>> {
        self.cases().find(|case| case.workload.id == id)
    }

    fn route(&self, id: &str) -> Option<&Route> {
        self.routes.iter().find(|route| route.id == id)
    }

    fn problems(&self) -> Result<Vec<String>, Error> {
        let mut problems = Vec::new();

        problems.extend(
            duplicates(self.routes.iter().map(|route| route.id.clone()))
                .map(|id| format!("route id '{id}' is not unique")),
        );
        problems.extend(
            duplicates(
                self.routes
                    .iter()
                    .map(|route| format!("{} {}", route.method, route.path)),
            )
            .map(|endpoint| format!("'{endpoint}' has more than one route")),
        );
        problems.extend(
            duplicates(self.workloads.iter().map(|workload| workload.id.clone()))
                .map(|id| format!("workload id '{id}' is not unique")),
        );

        for route in &self.routes {
            if !route.handler.respond.uses_the_request()? {
                problems.push(format!("route '{}' answers every request alike", route.id));
            }
            if !self.workloads.iter().any(|workload| workload.route == route.id) {
                problems.push(format!("route '{}' has no workload", route.id));
            }
        }

        for workload in &self.workloads {
            let Some(route) = self.route(&workload.route) else {
                problems.push(format!("workload '{}' has no route '{}'", workload.id, workload.route));
                continue;
            };
            let category = if route.validates_input() {
                Category::Validated
            } else {
                Category::Raw
            };
            if workload.category != category {
                problems.push(format!("workload '{}' must be tagged {category:?}", workload.id));
            }
        }
        Ok(problems)
    }
}

impl Reply {
    fn uses_the_request(&self) -> Result<bool, Error> {
        let template = match self {
            Self::Text(text) => Value::String(text.clone()),
            Self::Json(value) => value.clone(),
        };
        Ok(template::has_placeholder(&template)?)
    }
}

fn duplicates(values: impl Iterator<Item = String>) -> impl Iterator<Item = String> {
    let mut seen = BTreeSet::new();
    values.filter(move |value| !seen.insert(value.clone()))
}
